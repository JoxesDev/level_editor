# Funciones del editor web adaptadas a la app nativa

Origen de referencia: `C:\dev\musicgame\front`. La app continúa usando Rust/egui para edición, rodio para audio y el Player C# de Unity para la previsualización real. No requiere Next.js, Node ni un servidor web para ejecutarse.

| Funciones de referencia | Equivalente nativo |
| --- | --- |
| Vista vertical y vista DAW | Selector Vertical / DAW horizontal en Notas; bandas de audio, secciones, efectos, letras y Star Power |
| Instrumentos y dificultades | Seis instrumentos, cuatro dificultades, selector de pistas, crear/eliminar pistas y aliases de formatos existentes |
| Notas y sustains | Preset de duración, colocar/quitar, arrastrar, redimensionar holds, seleccionar múltiples notas o por recuadro |
| Edición de patrones | Seleccionar todo, copiar/cortar/pegar, duplicar, espejo, mover carriles/tiempo y cuantizar; las operaciones se pueden deshacer |
| Generación de dificultades | Origen e instrumento configurables, densidad por dificultad, reducción de acordes y conservación de frases Star Power |
| Pinceles | Notas, selección, efecto por código y secciones predefinidas/personalizadas |
| BPM y sincronización | Tempo inicial o desde cursor, mapa de cambios editable, Tap Tempo, offset y cambios de compás |
| Cuadrícula | Valores rectos y tresillos hasta 1/64, 1/24 y 1/48; colocación libre |
| Transporte | Audio a velocidad variable, seek, pasos según cuadrícula, metrónomo con acento por compás y bucle A/B |
| Mezclador multipista | Song, guitar, rhythm, bass, drums, keys, vocals y crowd; carga individual/en lote, volumen, mute, solo y waveform por stem |
| Paleta de efectos | Búsqueda y filtros, colores/parámetros, eventos personalizados y lista de eventos con Ir/editar/borrar |
| Generador de efectos | Cinco estilos, cuatro intensidades, cinco paletas, pistas, semilla y opciones; borrador revisable con Aplicar/Cancelar |
| Voces y karaoke | Timeline de frases y sílabas, texto/tiempos/duración, arrastre, división/unión Unicode, offset, zoom y seguimiento |
| Letras | Importación pegada o archivo LRC/YRC/NetEase/JSON, modo palabras/frases, principal/traducción/romanización; exportación LRC, LRC mejorado, YRC y JSON |
| Transcripción IA | Cliente HTTPS nativo Deepgram, modelo/idioma configurables, audio vocal o mezcla, proceso en segundo plano y revisión antes de aplicar |
| Archivos | Nuevo nivel, abrir carpeta, .chart, .beat y .beatproj; audio separado, arrastrar archivos y ejemplos nativos |
| Exportación | .chart, .beat, copiar JSON y ZIP con niveles, config.json, song.ini, portada y audios cargados |
| Sesión | Biblioteca local de proyectos con guardado automático, guardado de proyecto en archivo, copia de recuperación automática y al salir, recuperación explícita; clave de IA excluida de guardados |
| Pantalla completa y ayuda | Botón/F11 y guía de teclado dentro de la app; distribución adaptable al tamaño de ventana |

## Datos conservados

Los proyectos anteriores siguen abriendo con valores predeterminados para los campos nuevos. El texto `.chart` conserva BPM, compases, notas abiertas, sustains, frases Star Power, eventos y metadatos. El `.beat` conserva los datos editoriales adicionales bajo `editorData`, que Unity puede ignorar sin alterar su formato de juego. El `.beatproj` conserva también las rutas y ajustes de stems.

El mezclador es una herramienta del editor. Los archivos de audio se incluyen en el ZIP; la reproducción multipista de una partida depende de las funciones del propio juego. Star Power se conserva como dato de chart; su mecánica de puntuación depende del juego. La generación automática de efectos conserva la agrupación de cuatro pulsos de la referencia web; las guías de edición y el metrónomo sí usan el mapa de compases.

La instalación PWA, service worker, permisos del navegador y rotación/háptica móvil son específicos de la web. En escritorio se usa directamente el ejecutable nativo, el sistema de archivos y pantalla completa.

## Transcripción

Introduce una clave propia de Deepgram en la pestaña Lyrics o define `MUSICGAME_DEEPGRAM_API_KEY`. La clave permanece en la sesión y no se guarda en el proyecto ni en el paquete. Sólo se envía audio al pulsar la acción de transcripción. Se requiere conexión y una cuenta habilitada; las pruebas usan respuestas de ejemplo y no envían audio. El LRC sin tiempos de palabras requiere una distribución estimada de las palabras.

## Verificación

`tools\cargo.cmd test --workspace`: pruebas de edición, historial, interacción de UI, tamaños 1024/1380/1920, karaoke, generación, BPM/compases, importación/exportación, ZIP y recuperación. Los cambios de notas/efectos/letras se publican por el puente existente al Player C# de Unity.

Para ejecutar: `run.bat`. Opciones de arranque: `--file nivel.chart`, `--song carpeta`, `--demo showcase`, `--tab daw|notes|effects|lyrics|preview`, `--panel mixer|metadata|sync` y `--preview`.
