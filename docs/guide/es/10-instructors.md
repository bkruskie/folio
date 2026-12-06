# Docentes {#instructors}

Un estudiante puede darte su trabajo, un archivo de proyecto `.folio`, la huella de un punto de
control y los informes. Puedes comprobarlos en Folio sin añadir nada a tus propios proyectos.

## Modo revisión {#review-mode}

![Un proyecto abierto para revisar: solo lectura, con la comprobación del registro en el aviso.](img/instructor-review.webp)

**Archivo › Abrir › Revisar un archivo .folio** abre un proyecto en solo lectura. El aviso indica
que está en modo revisión y si el registro está intacto. Todas las herramientas de lectura siguen
disponibles: el trabajo, las fuentes, la evidencia, el historial del pasaje, las versiones, la
comparación, los mapas y los informes. No se puede cambiar nada, y tus notas no se añaden al
registro del estudiante. Al cerrar la revisión no queda nada en tu equipo.

## El papel de docente {#instructor-role}

Un grupo puede añadirte como su **docente**. Abre **Revisar › Grupo ↘ › Docente**, copia **tu
tarjeta de clave** y dásela al propietario del proyecto; esa persona la pega, compara la huella
contigo y te añade. Como docente, revisas, comentas y confirmas claves. No eres autor: nada de lo
que haces cuenta en las contribuciones ni en las estadísticas, y Folio no te permite pasar el
proyecto. Cuando un estudiante perdió su clave, abre su archivo para revisarlo, compara con él la
nueva huella y elige **Firmar una confirmación** en el Historial de claves; dale el texto que
aparece.

## Repetición {#replay}

**Revisar › Repetición** (también en el aviso de revisión) reproduce la historia del trabajo
versión por versión. Unas marcas muestran qué ocurrió después de cada versión: investigación,
sesiones de IA, traspasos, puntos de control, ejecuciones de código y cambios de clave. Detente en
cualquier versión para verla junto al trabajo final, pasaje por pasaje; haz clic en un pasaje del
trabajo final para ver su historia: quién lo escribió, las fuentes y la evidencia que cita, y
cualquier sugerencia de IA y lo que el estudiante hizo con ella. La **barra espaciadora** reproduce
o pausa, las **flechas** avanzan o retroceden un paso, **Inicio** y **Fin** saltan a los extremos.
Con el movimiento reducido, la repetición avanza sin animaciones, y cada paso se anuncia a los
lectores de pantalla.

## Comprobar una huella {#fingerprint}

Si el estudiante te dio antes un punto de control, pégalo en **Huella anterior**, en el aviso, y
elige **Comparar**. Folio dice si el proyecto continúa desde él («Encontrada en el evento N: todo
hasta ese punto es el registro que viste entonces») o no. **Puntos de control registrados en este
proyecto** enumera cada punto de control que creó el estudiante y si cada uno sigue en el registro.

## Comprobar un archivo entregado {#submitted-file}

**Comprobar un archivo entregado** en el aviso compara un archivo de Word o PDF que entregó el
estudiante con cada exportación que Folio registró en el proyecto. Una coincidencia exacta dice qué
trabajo, cuándo, en qué formato y qué versión. Un archivo cambiado después de exportarse no
coincide con nada (volver a guardar un archivo lo cambia). Folio solo lee el archivo; no registra
nada.

## La vista general {#overview}

Un proyecto abierto para revisar muestra primero su **vista general**. Un estudiante ve la misma
página en **Revisar › Vista general** («lo que verá tu docente»). Solo lee; no cambia nada.

### Registro {#overview-record}

Si el registro está intacto (la huella de cada evento es correcta) o dónde se rompe la cadena, si
los datos del proyecto coinciden con él, la huella del registro y cada punto de control que creó
el estudiante, con la indicación de si el registro sigue continuando desde él. En un proyecto en
grupo, también se comprueban las copias combinadas.

### Estado del documento {#overview-health}

Citas, escritura, originalidad (tal como la ejecutó el estudiante por última vez) y accesibilidad
(imágenes sin descripción, niveles de título saltados, tablas sin fila de encabezado), cada una con
sus problemas pendientes; **Ir** abre el lugar.

### Uso de IA {#overview-ai}

Sesiones, modelos, sugerencias y qué fue de ellas, y cada pasaje con ayuda de IA: insertado, todavía
en el trabajo, y si se conservó tal cual, se cambió o se quitó. **Declaración de uso de IA** abre la
declaración completa.

### Traspasos {#overview-handoffs}

En proyectos en grupo: los miembros, quién tuvo el proyecto y cuándo, si la firma de cada traspaso
se verifica con la clave de quien lo envió, los cambios y confirmaciones de clave, las copias
combinadas y lo que aún está pendiente.

## Revisión de la clase {#class-review}

**Archivo › Abrir › Revisar varios…** lee cada archivo `.folio` de una carpeta, en segundo plano,
con el progreso y **Detener**. Cada archivo se verifica y se lee en su propia copia temporal: no se
añade nada a tu biblioteca y no se escribe nada de vuelta. La lista de la clase muestra el
estudiante o el grupo, el trabajo, las palabras, el estilo, el estado del registro, el punto de
control, los problemas pendientes de cada revisión, las sesiones de IA y la coincidencia con el
archivo entregado. Ordena por el encabezado de cualquier columna, filtra por nombre o muestra solo
las filas que conviene mirar. **Abrir** abre una entrega en su vista general; **Lista de la clase**
te devuelve a la lista.

**Cotejar archivos entregados…** toma una carpeta con los trabajos que entregaron los estudiantes y
empareja cada archivo, por sus bytes exactos, con las exportaciones registradas en los proyectos.

### Puntos de control de una clase {#class-review-checkpoints}

Escribe la huella de un estudiante con **Indicar…** en su fila, o lee muchas a la vez con **Puntos
de control desde un archivo…**: un archivo CSV o de texto con una línea por estudiante (su nombre o
el nombre del archivo, y después la huella). Cada una se comprueba con el registro de ese
estudiante: «Continúa» o «No está en este registro».

## Informes para docentes {#instructor-reports}

- **Informe de procedencia** y **Declaración de uso de IA** (pestaña Revisar): lo que se registró,
  incluidas las contribuciones de cada persona en los proyectos en grupo.
- El **informe para docentes** (Archivo › Exportar): un único PDF con el trabajo, la comprobación
  del registro, los puntos de control y cómo usarlos, y los informes.

Lo que los informes pueden decirte y lo que no: muestran la actividad observada y registrada. No
pretenden demostrar quién escribió una frase, y Folio nunca ejecuta una «detección de IA» basada en
el estilo.

## Dar retroalimentación {#feedback}

En modo revisión, **Dar retroalimentación** en el aviso (o **Revisar › Retroalimentación**) abre el
panel Retroalimentación. Lo que escribes allí se guarda en tu equipo, solo para esta entrega (el
proyecto y la huella de su registro cuando lo revisaste), así que puedes cerrar Folio y volver más
tarde. El trabajo y el registro del estudiante nunca cambian: tus comentarios le llegan solo como un
archivo firmado. El panel muestra tu nombre y la huella de tu clave; indica antes tu nombre en
**Archivo › Información**.

## Comentarios y resaltados {#feedback-comments}

Selecciona palabras del trabajo. La barra **Retroalimentación**, encima de la página, las resalta
con un significado (**Bien logrado**, **Poco claro**, **Necesita una fuente**, **Revisar esto**) o
añade un **Comentario** en el margen (también funciona Ctrl+Alt+M). Tus comentarios se dibujan en el
margen con tu color, junto a los comentarios del propio estudiante, que siguen en solo lectura.
Edita o quita los tuyos; cambia el nombre de los significados, añade otros propios (hasta doce) o
cambia cómo se muestra cada uno en **Significados de los resaltados**.

## Rúbrica {#feedback-rubric}

**Desde las instrucciones** redacta criterios a partir de las instrucciones del encargo: cada viñeta
o línea numerada, o cada frase que pide algo, se convierte en un criterio con cuatro niveles (4, 3,
2 y 1 puntos). Es una división sencilla, igual cada vez; edita los criterios, los niveles y los
puntos. Añade tus propios campos: texto (un comentario general), un número (una penalización por
retraso; marca **Sumar al total** para que cuente) o una casilla. **Vincular selección** une un
criterio a las palabras seleccionadas en el trabajo. **Guardar como plantilla** conserva la rúbrica
sin ninguna elección, para reutilizarla con toda la clase. Tú eliges cada nivel; Folio solo suma los
puntos que elegiste y nunca califica un trabajo.

## Preguntas para el estudiante {#feedback-questions}

Folio sugiere preguntas a partir de lo que muestra el registro, cada una marcada como sugerencia y
con los hechos en que se basa: una conclusión que cambió mucho cerca del final, un pasaje que vino
de una sugerencia de IA y se lee casi como se sugirió, una fuente citada pero nunca abierta en
Folio, una cita que se apoya en una evidencia que el estudiante rechazó después. En cada una,
elige **Conservar**, **Editar** o **Descartar**, y añade las tuyas. Ninguna es un veredicto; piden al estudiante
que explique.

## Comprobación puntual de citas {#feedback-spot-check}

En modo revisión, cada cita del trabajo es un botón. Haz clic en ella (o pulsa Intro sobre ella)
para ver en qué se apoya: las palabras de la evidencia tal como están en la fuente, la página, si
Folio las encontró palabra por palabra, la imagen en el caso de una figura y los seis pasos de la
cita.

## El archivo de comentarios {#feedback-file}

**Enviar › Guardar archivo de comentarios** escribe un archivo `.folio-feedback` firmado con tu
clave y ligado a la entrega. Séllalo con una contraseña (de al menos 8 caracteres) si viaja por
correo electrónico, y comunica la contraseña al estudiante por otra vía. Folio anota el SHA-256 del
archivo en tu propio registro.

## PDF de comentarios {#feedback-pdf}

**Enviar › Guardar PDF** escribe el trabajo con tus comentarios en el margen, la rúbrica con
niveles, puntos y campos, tus preguntas y una vista general: si el registro está intacto, su huella,
si los datos del proyecto coinciden con él y los recuentos de la revisión de citas.

## Abrir los comentarios (estudiantes) {#feedback-student}

**Revisar › Abrir retroalimentación** (o el panel Retroalimentación) abre el archivo que te envió tu
docente. Folio comprueba la firma, que el archivo sea para este proyecto y que un docente del que ya
tienes comentarios siga usando la misma clave; un archivo modificado o dirigido a otro proyecto se
rechaza con el motivo. Si cambiaste el trabajo desde que lo entregaste, Folio lo indica y coloca
cada comentario junto a sus palabras cuando puede; el resto aparece como «no se pudo colocar». Los
comentarios aparecen en el margen con el color de tu docente: respóndelos y resuélvelos como de
costumbre. La rúbrica y las preguntas están en el panel, con los pasajes que cambiaste desde
entonces. Abrir el archivo queda anotado en el registro de tu proyecto, con la huella de la clave
del docente.

Si tu docente edita un comentario y te envía un archivo nuevo, al abrirlo no se añade un segundo
comentario: el mismo comentario del margen muestra sus palabras nuevas como **editado**, con las
anteriores conservadas. Los comentarios que no cambió quedan igual. Tú no puedes cambiar las
palabras de tu docente.
