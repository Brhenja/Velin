# Assets propios de la versión en Rust

- `OpenSans-Latin.ttf`: Open Sans Regular (de la familia variable original, en peso 400 y ancho 100), recortada a alfabeto latino
  (español, inglés, portugués, alemán, francés, italiano, polaco, turco...), cirílico, puntuación y flechas. Pesa unos pocos KB en vez
  de los casi 1 MB de una fuente completa: `fontdue` procesa todas las letras de una fuente al cargarla, y eso era lo que más memoria gastaba al arrancar.
- `OFL-OpenSans.txt`: la licencia (SIL Open Font License 1.1) de Open Sans. Hay que conservarla junto con la fuente.

Open Sans es © The Open Sans Project Authors (https://github.com/googlefonts/opensans).
