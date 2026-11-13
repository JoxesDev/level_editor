# Efectos y keyframes

En **Efectos**, el catálogo organiza los efectos en cinco categorías desplegables:
**Cámara** (pulso de temblor, shake continuo, zoom, rebote y rotación), **Colores**
(fondo y elementos), **Pantalla** (flash, viñeta, ruido, blackout y filtros), **Elementos**
(pulso, giro, opacidad y distorsión) y **Ambiente** (partículas, lluvia y
distorsión del fondo). La búsqueda filtra por efecto o categoría y abre los
grupos con resultados, aunque estuvieran cerrados. Cada efecto se añade en el cursor.
Las propiedades se añaden con un valor fijo y la animación se activa desde la
casilla **Keyframes** de **Propiedades**. El catálogo completo y el generador
están en **Más herramientas**.

**Impacto de cámara** añade un zoom corto que vuelve a la escala normal.
**Barrido de cámara** inclina la cámara y la devuelve al centro. Ambos presets
crean keyframes editables. En **Ambiente**, **Ráfaga de chispas** y **Anillo de
impacto** usan las texturas de VFXTextureMaker. **Espectro de audio** dibuja
barras de frecuencia en la parte inferior. Ajusta opacidad, duración, color,
sensibilidad, altura, número de bandas y modo espejo desde Propiedades. El
espectro se renderiza en la previsualización de Unity y durante el juego.

## Personalización de todos los efectos

Selecciona cualquier bloque para abrir sus propiedades. Además de inicio,
duración y valor principal, **Personalización** muestra las opciones del efecto.
El botón **Aplicar cambios** queda fijo mientras desplazas el inspector. Las
ediciones se confirman juntas y admiten deshacer/rehacer. **Restablecer
personalización** recupera las opciones adicionales originales del bloque.

| Efecto | Opciones |
| --- | --- |
| Ruido | Opacidad, estática/grano/líneas/interferencia/combinado, densidad, escala, velocidad, bandas TV, dos colores, mezcla y semilla. |
| Viñeta | Opacidad, suavidad del borde y color. |
| Flash de pantalla | Opacidad, hasta tres colores, doce patrones, frecuencia y caída. |
| Blackout | Opacidad y color de la capa. |
| Desenfoque | Intensidad, radio y dirección horizontal/vertical/ambas. |
| Píxel | Intensidad, tamaño y proporción de los píxeles. |
| Barras | Intensidad, tamaño, arriba/abajo, lados o cuatro lados, y color. |
| Ojo de pez | Intensidad, curvatura, zoom, centro y tratamiento de los bordes. |
| Glitch | Intensidad, velocidad, bandas, desplazamiento, separación RGB, líneas y semilla. |
| Glow | Intensidad, radio, umbral, ganancia y color. |
| Zoom y rotación de cámara | Valor y centro del movimiento. |
| Shake | Intensidad, frecuencia, ejes y semilla; el pulso conserva su caída. |
| Rebote de cámara | Intensidad, repetición al ritmo, intervalo de beats, recuperación y rebote del HUD. |
| Pulso y giro de elementos | Tamaño/ángulo, destinos, repetición, frecuencia y forma del movimiento. |
| Flash y temblor de elementos | Intensidad, destinos; flash con color y repetición; temblor con frecuencia, ejes y semilla. |
| Nieve, lluvia reactiva, estrellas, tormenta y viento | Tipo, cantidad, tamaño, velocidad, vida, ángulo, dispersión, turbulencia, reacción musical, forma, color y semilla. |
| Lluvia | Emisión, tamaño, velocidad, vida, ángulo, dispersión, color y semilla. |
| Ráfaga de partículas | Cantidad, duración/vida, tamaño, velocidad, ángulo, dispersión, centro, color y semilla. |
| Emisión y opacidad de partículas | Multiplicador de emisión u opacidad, independientes del ambiente. |
| Colores | Selector de color y transiciones por keyframes. |
| Opacidad de elementos | Opacidad y selección de destinos. |
| Distorsiones | Intensidad, frecuencia y velocidad; selección de destinos para elementos. |

Los keyframes animan el valor principal o el color. Las opciones adicionales son
constantes dentro de cada bloque; usa bloques consecutivos para cambiarlas con
el tiempo. Los ambientes usan cambios por pasos. Una ráfaga se emite una sola
vez al inicio y su duración controla la vida de las partículas.

Los eventos antiguos de pulso, giro, rebote, lluvia, emisión y colores también
se pueden editar: se convierten al bloque configurable al pulsar **Aplicar
cambios**. Los comandos de parada solo detienen un efecto; su personalización
está en el bloque de inicio. Los eventos personalizados desconocidos conservan
su editor de código.

El editor detecta `unity-preview/MusicGamePreview.exe` automáticamente.
`MUSICGAME_PREVIEW_EXE` permite elegir otro Player. Reinicia la previsualización
si estaba abierta durante la compilación de un Player actualizado.

## Nuevos efectos

- **Opacidad de elementos**: regula la transparencia, de 0 (invisible) a 1
  (normal). En **Aplicar a**, elige **Todos** o **A elección** para marcar notas,
  receptores, carriles, letras de teclas, puntuación, combo, juicio y letras de
  la canción. Las notas nuevas y las colas de hold reciben el efecto también.
  Con **A elección**, marca al menos un elemento y pulsa **Aplicar cambios**.
  Una selección vacía no afecta a ningún elemento; el inspector lo indica y
  desactiva Aplicar cambios hasta que elijas un destino. **Validar Nivel** también
  señala los bloques guardados sin destinos. **Todos** aplica la opacidad a todo
  el conjunto de elementos.
- **Pulso de temblor**: es el antiguo `bg.shake`, con su sacudida y decaimiento.
  **Shake continuo** mantiene el temblor durante todo el bloque. Permite regular
  intensidad, frecuencia y ejes (horizontal, vertical, ambos, rotación o todos).
- **Distorsión de elementos** y **Distorsión del fondo**: deforman la geometría
  y la textura con ondas animadas. La primera admite la misma selección de
  elementos; la segunda actúa sobre la imagen de fondo. Ajusta intensidad,
  frecuencia de las ondas y velocidad. Un fondo de color uniforme no contiene
  detalles de imagen que se puedan deformar.
- **Blackout**: una capa negra sobre el juego completo, incluido el HUD.
  Oscuridad 1 cubre toda la pantalla; los keyframes permiten crear fundidos.

Los efectos nuevos admiten inicio, duración y keyframes desde Propiedades;
el pulso de temblor conserva su configuración original.

**Pantalla** también incluye **Desenfoque**, **Desenfoque por píxel**,
**Barras cinematográficas**, **Ojo de pez**, **Glitch** y **Glow**. La intensidad
va de 0 a 1 y admite keyframes, duración y mantener el valor al finalizar.
Se aplican al render del juego, incluidas las letras y el HUD. Una intensidad
de barras de 0.5 aproxima el encuadre de cine; 0 elimina las barras.

En **Ambiente**, añade **Nieve**, **Lluvia reactiva**, **Cielo estrellado**,
**Tormenta** o **Viento** para cambiar las partículas que reaccionan a la música.
El inspector permite cambiar el tipo; sus keyframes cambian por pasos.
**Opacidad de partículas** controla de 0 (ocultas) a 1, incluyendo los bursts
y la lluvia de los eventos antiguos. El tipo y la opacidad tienen pistas
independientes. Para conservar un ambiente hasta el final, amplía el bloque
o activa **Mantener valor al finalizar**.

Los canales nuevos son `screen.blur`, `screen.pixelate`, `screen.letterbox`,
`screen.fisheye`, `screen.glitch`, `screen.glow`, `bg.particles.opacity` y
`bg.particles.style` (0 nieve, 1 lluvia, 2 estrellas, 3 tormenta, 4 viento).
Viajan dentro de los eventos `fx.keyframes` ya usados por el juego.
El final del bloque restaura los valores previos, salvo que actives **Mantener
valor al finalizar**. Las animaciones usan el tiempo de la canción y se
recalculan al saltar o retroceder. La selección es independiente por elemento:
una opacidad para notas puede convivir con otra para receptores.

Selecciona un bloque para editar **Inicio** y **Duración**, en segundos, y pulsa
**Aplicar cambios**. El centro del bloque permite moverlo; sus bordes permiten
ajustar el inicio o el final. Alt permite arrastrar sin ajuste a la cuadrícula.
Los eventos puntuales se pueden mover y no muestran una duración ficticia.
Los efectos continuos mueven también su evento de parada. Deshacer recupera
la operación completa.

El arrastre sigue el recorrido completo del mouse y conserva la posición al
detenerlo, incluso si el bloque sale de la vista. Al soltar el botón izquierdo
se confirma una única operación; **Esc** cancela el cambio. La regla, la onda
de audio y el espacio vacío permiten mover el cursor de reproducción sin
modificar los bloques. El desplazamiento horizontal funciona también sobre
los bloques, y **Ajustar** conserva el zoom elegido al cambiar de fotograma.

Al activar **Keyframes**, el valor fijo se conserva en ambos extremos del bloque.
Después puedes editar cada punto para crear la transición. Al desactivarlos,
el efecto conserva el valor evaluado en el cursor. Estos cambios se confirman
con **Aplicar cambios** y se pueden deshacer. Las animaciones guardadas se
mantienen al abrir el proyecto.

Cada bloque animado tiene keyframes con tiempo local y un valor o color.
**+ En el cursor** añade un punto interpolado dentro del bloque; los diamantes
y la curva permiten seleccionarlo. El tiempo, valor y transición se editan
en Propiedades. **Lineal**, **Suave** y **Por pasos** describen la transición
desde el punto seleccionado al siguiente. Cambiar la duración reescala los
tiempos de todos sus puntos. Mantener valor al finalizar es opcional; por
defecto, los colores mantienen su valor y los demás efectos recuperan la
configuración normal al terminar el bloque.

Las pistas se organizan automáticamente por propiedad. Los bloques superpuestos
ocupan filas separadas para poder seleccionarlos. En una misma propiedad,
prevalece el último bloque activo; propiedades distintas se combinan.
El desplazamiento y el zoom son independientes del cursor de reproducción.
**Ver cursor** centra la zona actual y **Ajustar** muestra el nivel completo.

Los keyframes se conservan en `.beatproj`, `.beat` y `.chart`, y los interpreta
Unity usando el reloj de la canción. El reproductor de previsualización debe
incluir esta versión de los scripts del juego.

## Reglas de diseño

- Un catálogo para añadir, un inspector contextual para editar y una línea de
  tiempo para ordenar. Las acciones aparecen junto al contenido que modifican.
- Separación consistente de 8–12 px entre grupos, títulos con jerarquía y texto
  secundario con contraste suficiente sobre el fondo oscuro.
- Una acción principal de confirmación por edición. Las funciones avanzadas se
  despliegan bajo demanda; no se duplican botones de creación de pistas.
- Selección visible con borde de acento, duración expresada en segundos y asas
  de recorte. Las etiquetas y los dibujos se recortan dentro de sus paneles.
- Desplazamiento vertical en catálogo, inspector y pistas. Los elementos
  solapados conservan su propia fila y área de interacción.
- Cambios de documento con deshacer/rehacer; reproducción y selección no crean
  entradas en el historial.
