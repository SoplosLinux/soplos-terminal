# Plan: terminal propia (sin xterm.js)

Objetivo: que soplos-terminal sea una terminal completa e independiente, sin motores de
terceros. Fecha de las ISOs: 1 de enero de 2027.

## Arquitectura

- **Rust (`src-tauri/src/vt/`)**: intérprete de secuencias VT, rejilla de celdas, scrollback,
  pantalla alternativa, modos, respuestas al programa (DA, DSR, CPR, tamaño en píxeles) y
  protocolo de imágenes kitty. Es la fuente de verdad.
- **Protocolo hacia la página**: tras cada lectura del PTY, Rust manda solo las líneas que han
  cambiado (binario), el cursor, los modos y el título.
- **Página (`src/lib/`)**: copia de las líneas, renderizador propio (WebGL2 / Canvas2D, ya hecho
  en `renderer.ts`), teclado, ratón, selección, scroll, búsqueda, enlaces, imágenes.

## Fases

1. [x] Rust: intérprete, rejilla, scrollback, pantalla alternativa, modos, respuestas. Tests.
2. [x] Rust: protocolo binario de actualización y conexión con el PTY.
3. [x] Página: copia de líneas, renderizador sobre esa copia, teclado, ratón, selección, scroll.
4. [x] Imágenes kitty ancladas a la línea; búsqueda; enlaces.
5. [x] Quitar xterm.js y sus addons del código y de `package.json`.
6. [ ] Probarlo en la app (`npm run tauri dev`) y corregir lo que falle.
7. [ ] Revisar CHANGELOG, README (menciona xterm.js) y metainfo; comentarios de `kitty.rs`.

## Estado (17-12, 00:40)

- Compila (`cargo check`, `svelte-check`, `vite build`); tests: 41 del backend, 4 de la página.
- **No probado todavía en la app.**
- Pendiente conocido: el texto no se recoloca (reflow) al cambiar el ancho; las líneas del
  historial se quedan con el ancho que tenían.
