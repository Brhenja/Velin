//! Los argumentos de la JVM que Velin agrega al lanzar (memoria, recolector de basura, codificación). Port de `JavaArgsBuilder.cs`.
//! Los flags dependen de la JVM: OpenJ9 (Semeru) NO entiende los de G1/HotSpot y tiene su propio juego; GraalVM corre sobre HotSpot
//! y usa los mismos que Temurin.

use super::java_info::JavaFlavor;
use super::system_info;

/// Con los datos de ESTA PC (núcleos y RAM total).
pub fn build(ram_mb: i32, flavor: JavaFlavor, optimized: bool) -> Vec<String> {
    let total_ram_mb = system_info::memory().map(|m| m.total_mb).unwrap_or(0);
    build_with(ram_mb, flavor, optimized, system_info::cores(), total_ram_mb)
}

/// Igual, pero con los datos de la PC a la vista (núcleos y RAM total en MB; 0 = no se sabe), para poder probarlo.
pub fn build_with(ram_mb: i32, flavor: JavaFlavor, optimized: bool, cores: usize, total_ram_mb: i64) -> Vec<String> {
    if !optimized {
        return minimal(ram_mb);
    }
    if flavor == JavaFlavor::OpenJ9 {
        return openj9(ram_mb);
    }
    if is_weak_machine(ram_mb, cores, total_ram_mb) {
        light(ram_mb)
    } else {
        aikar(ram_mb)
    }
}

/// PC justa: 2 núcleos o menos, 4 GB de RAM o menos, o un heap chico (hasta 1,5 GB). Ahí G1 gasta hilos y memoria extra (marcado
/// concurrente, conjuntos recordados) que no compensa: el recolector serial es más liviano. Es un criterio práctico, no un benchmark:
/// quien lo prefiera puede apagar los flags optimizados en Ajustes.
pub fn is_weak_machine(ram_mb: i32, cores: usize, total_ram_mb: i64) -> bool {
    cores <= 2 || ram_mb <= 1536 || (total_ram_mb > 0 && total_ram_mb <= 4096)
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// Para PCs justas (HotSpot / GraalVM): recolector serial; el heap arranca chico y crece según haga falta.
pub fn light(ram_mb: i32) -> Vec<String> {
    let mut args = strings(&["-XX:+IgnoreUnrecognizedVMOptions"]);
    args.push(format!("-Xms{}M", ram_mb.min(512)));
    args.push(format!("-Xmx{ram_mb}M"));
    args.extend(strings(&[
        "-XX:+UseSerialGC",
        "-XX:+DisableExplicitGC",
        "-XX:-UsePerfData", // no escribe los archivos de monitoreo de la JVM en disco
        "-Dfile.encoding=UTF-8",
        "-Dsun.rmi.dgc.server.gcInterval=2147483646",
        "-Dsun.rmi.dgc.client.gcInterval=2147483646",
    ]));
    args
}

/// Sin optimizaciones: solo memoria y codificación.
pub fn minimal(ram_mb: i32) -> Vec<String> {
    vec![format!("-Xms{}M", ram_mb.min(512)), format!("-Xmx{ram_mb}M"), "-Dfile.encoding=UTF-8".to_string()]
}

/// OpenJ9: política de GC "gencon" (la recomendada para juegos y aplicaciones interactivas) y caché de clases compartida (acelera
/// mucho los arranques siguientes). Nada de flags `-XX` de G1.
pub fn openj9(ram_mb: i32) -> Vec<String> {
    vec![
        format!("-Xms{ram_mb}M"),
        format!("-Xmx{ram_mb}M"),
        "-Xgcpolicy:gencon".to_string(),
        "-Xshareclasses:name=velin".to_string(),
        "-Dfile.encoding=UTF-8".to_string(),
        "-Dsun.rmi.dgc.server.gcInterval=2147483646".to_string(),
        "-Dsun.rmi.dgc.client.gcInterval=2147483646".to_string(),
    ]
}

/// Aikar's Flags adaptados para cliente: minimizan los picos de lag del recolector de basura (G1GC).
pub fn aikar(ram_mb: i32) -> Vec<String> {
    let mut args = strings(&["-XX:+IgnoreUnrecognizedVMOptions"]); // si una versión de Java no conoce un flag, lo ignora en vez de no arrancar
    args.push(format!("-Xms{ram_mb}M"));
    args.push(format!("-Xmx{ram_mb}M"));
    // A propósito NO se usa -XX:+AlwaysPreTouch: reserva TODA la RAM configurada de una vez al arrancar. En un servidor (que corre días)
    // no se nota, pero en un launcher de cliente puede trabar la PC un instante justo al iniciar el juego.
    args.extend(strings(&[
        "-XX:+UseG1GC",
        "-XX:+ParallelRefProcEnabled",
        "-XX:MaxGCPauseMillis=200",
        "-XX:+UnlockExperimentalVMOptions",
        "-XX:+DisableExplicitGC",
        "-XX:G1NewSizePercent=30",
        "-XX:G1MaxNewSizePercent=40",
        "-XX:G1HeapRegionSize=8M",
        "-XX:G1ReservePercent=20",
        "-XX:G1HeapWastePercent=5",
        "-XX:G1MixedGCCountTarget=4",
        "-XX:InitiatingHeapOccupancyPercent=15",
        "-XX:G1MixedGCLiveThresholdPercent=90",
        "-XX:G1RSetUpdatingPauseTimePercent=5",
        "-XX:SurvivorRatio=32",
        "-XX:MaxTenuringThreshold=1",
        // Extra, seguros (no afectan mods ni jugabilidad):
        "-XX:+UseStringDeduplication", // reduce RAM al no duplicar strings idénticos en memoria
        "-XX:-UsePerfData",            // no escribe los archivos de monitoreo de la JVM en disco
        "-Dfile.encoding=UTF-8",
        "-Dsun.rmi.dgc.server.gcInterval=2147483646", // evita pausas periódicas innecesarias del RMI
        "-Dsun.rmi.dgc.client.gcInterval=2147483646",
    ]));
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has(args: &[String], flag: &str) -> bool {
        args.iter().any(|a| a == flag)
    }

    #[test]
    fn sin_optimizar_solo_hay_memoria_y_codificacion() {
        let args = build_with(4096, JavaFlavor::HotSpot, false, 8, 16384);
        assert_eq!(args, vec!["-Xms512M", "-Xmx4096M", "-Dfile.encoding=UTF-8"]);
        // Con poca RAM el inicial es el mismo que el máximo.
        assert_eq!(minimal(256), vec!["-Xms256M", "-Xmx256M", "-Dfile.encoding=UTF-8"]);
        // Sin optimizar da igual la JVM.
        assert_eq!(build_with(4096, JavaFlavor::OpenJ9, false, 8, 16384), args);
    }

    #[test]
    fn una_pc_potente_usa_los_flags_de_aikar_con_g1() {
        let args = build_with(4096, JavaFlavor::HotSpot, true, 8, 16384);
        assert_eq!(args[0], "-XX:+IgnoreUnrecognizedVMOptions");
        assert!(has(&args, "-Xms4096M") && has(&args, "-Xmx4096M"));
        assert!(has(&args, "-XX:+UseG1GC") && has(&args, "-XX:MaxGCPauseMillis=200"));
        assert!(!has(&args, "-XX:+AlwaysPreTouch"), "reserva toda la RAM de golpe: a propósito no se usa");
        assert!(!has(&args, "-XX:+UseSerialGC"));
        // GraalVM corre sobre HotSpot: mismos flags.
        assert_eq!(build_with(4096, JavaFlavor::GraalVm, true, 8, 16384), args);
        assert_eq!(args.len(), 24);
    }

    #[test]
    fn una_pc_justa_usa_el_recolector_serial() {
        let args = build_with(4096, JavaFlavor::HotSpot, true, 2, 16384);
        assert!(has(&args, "-XX:+UseSerialGC") && !has(&args, "-XX:+UseG1GC"));
        assert!(has(&args, "-Xms512M") && has(&args, "-Xmx4096M"), "el heap arranca chico y crece");
        assert_eq!(args.len(), 9);
    }

    #[test]
    fn los_criterios_de_pc_justa() {
        assert!(is_weak_machine(4096, 2, 16384)); // 2 núcleos
        assert!(is_weak_machine(4096, 1, 0));
        assert!(is_weak_machine(1536, 8, 16384)); // heap chico
        assert!(is_weak_machine(4096, 8, 4096)); // 4 GB de RAM
        assert!(!is_weak_machine(1537, 3, 4097));
        assert!(!is_weak_machine(4096, 8, 0)); // 0 = no se sabe la RAM: no cuenta como justa
    }

    #[test]
    fn openj9_tiene_su_propio_juego_sin_flags_de_g1() {
        let args = build_with(4096, JavaFlavor::OpenJ9, true, 1, 2048); // aunque la PC sea justa
        assert!(has(&args, "-Xgcpolicy:gencon") && has(&args, "-Xshareclasses:name=velin"));
        assert!(has(&args, "-Xms4096M") && has(&args, "-Xmx4096M"));
        assert!(!args.iter().any(|a| a.starts_with("-XX:")), "OpenJ9 no entiende los -XX de HotSpot: {args:?}");
    }

    #[test]
    fn la_version_para_esta_pc_da_algo_valido() {
        let args = build(2048, JavaFlavor::HotSpot, true);
        assert!(has(&args, "-Xmx2048M") && has(&args, "-Dfile.encoding=UTF-8"));
    }
}
