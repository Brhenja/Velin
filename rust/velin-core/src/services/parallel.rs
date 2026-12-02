use std::sync::Mutex;
use std::thread;

/// Procesa los elementos con varios hilos a la vez (por ejemplo las miles de descargas de assets). Cada hilo saca el siguiente
/// elemento de una cola compartida, así que ninguno se queda esperando mientras otro tiene trabajo. Vuelve cuando se terminó todo.
pub fn run_parallel<T, F>(items: Vec<T>, workers: usize, work: F)
where
    T: Send,
    F: Fn(T) + Sync,
{
    if items.is_empty() {
        return;
    }
    let workers = workers.max(1).min(items.len());
    let queue = Mutex::new(items.into_iter());
    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let next = queue.lock().unwrap().next();
                match next {
                    Some(item) => work(item),
                    None => break,
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn procesa_cada_elemento_una_sola_vez() {
        let seen = Mutex::new(HashSet::new());
        let count = AtomicUsize::new(0);
        run_parallel((0..200).collect::<Vec<i32>>(), 8, |n| {
            seen.lock().unwrap().insert(n);
            count.fetch_add(1, Ordering::SeqCst);
        });
        assert_eq!(count.load(Ordering::SeqCst), 200);
        assert_eq!(seen.lock().unwrap().len(), 200);
    }

    #[test]
    fn con_un_solo_hilo_y_con_la_lista_vacia() {
        let sum = AtomicUsize::new(0);
        run_parallel(vec![1usize, 2, 3], 1, |n| {
            sum.fetch_add(n, Ordering::SeqCst);
        });
        assert_eq!(sum.load(Ordering::SeqCst), 6);
        run_parallel(Vec::<usize>::new(), 4, |_| panic!("no debería llamarse"));
        // Más hilos que elementos: no pasa nada.
        run_parallel(vec![5usize], 64, |n| {
            sum.fetch_add(n, Ordering::SeqCst);
        });
        assert_eq!(sum.load(Ordering::SeqCst), 11);
    }
}
