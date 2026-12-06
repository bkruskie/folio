# Proyectos en grupo {#group-projects}

Un proyecto en grupo pasa de un miembro al siguiente. El Folio de cada miembro firma lo que hizo,
de modo que el registro muestra quién hizo qué, sin que nadie lo estime.

## Miembros y claves {#group}

![El diálogo Grupo: tu nombre y tu clave, los miembros y sus partes.](img/group-dialog.webp)

**Revisar › Grupo** muestra tu nombre y tu **clave** (una huella breve como `ab12-cd34-ef56-7890`),
los miembros con sus claves y la parte de cada persona tal como se registró: trabajo, fuentes,
evidencia, afirmaciones, comentarios, uso de IA, etc. Son recuentos de acciones registradas, nunca
porcentajes.

Tu clave se crea en este equipo la primera vez que se inicia Folio y nunca sale de él. La primera vez
que recibas algo de alguien, compara con esa persona las huellas en voz alta.

## Pasar el proyecto {#hand-offs}

**Revisar › Pasar a un miembro** guarda el proyecto como un archivo `.folio` firmado para el
siguiente miembro (puedes sellarlo con una contraseña). Tu copia queda en solo lectura hasta que el
proyecto vuelva, para que dos personas no lo cambien a la vez.

**Revisar › Recibir** abre un archivo que te pasó un miembro. Folio comprueba la firma y que
continúa tu copia antes de añadir nada, y luego muestra **qué cambió desde que lo tuviste**: por
persona y por pasaje.

## Cuando las dos copias cambiaron {#combining}

Si tú cambiaste el proyecto y otro miembro también, después de separarse las copias, Folio se niega a
tratar una como continuación de la otra y explica por qué. Puedes abrirla como **copia aparte** o
**combinar** las dos: busca **Combinar una copia** en la paleta de comandos (**Ctrl+K**). Al
combinar se muestra cada pasaje que difiere, y tú eliges.

### Rupturas de clave y comentarios del docente al combinar {#combine-carried}

Una copia puede traer cosas que nunca se mezclan con el trabajo: una **ruptura de clave** (un
miembro que continuó con una clave nueva sin que nadie pudiera confirmarla) y **comentarios del
docente** abiertos en esa copia. Al combinar aparecen en **Se conservan tal cual**. Folio comprueba
primero cada uno —la ruptura, con su firma por la clave nueva y su lugar en el registro; los
comentarios, con la firma del docente y las palabras que colocó— y luego lo traslada entero. La
ruptura sigue visible en el registro combinado, en los nombres y en los informes; los comentarios
siguen siendo del docente, con su firma. Si las dos copias abrieron el mismo archivo de comentarios,
se conserva una sola vez y las respuestas de ambas quedan en los mismos comentarios. Folio solo se
niega a combinar lo que no puede resolver: dos rupturas distintas para el mismo miembro (o una
ruptura en una copia y una clave nueva confirmada en la otra), un docente que firma con dos claves,
o una ruptura o unos comentarios que no coinciden con su firma o su registro. Se muestra el motivo y
siempre puedes abrir el archivo como copia aparte.

### Archivos, sesiones de IA, conceptos y notas al combinar {#combine-kinds}

Combinar une más que el trabajo escrito. El diálogo cuenta cada tipo: lo que se **añade** de la
otra copia, lo que se **incorpora** porque solo esa persona lo cambió y lo que **se conserva tal
cual** en la tuya, con quién hizo lo añadido.

- Los **archivos** se guardan por su contenido. Un archivo que tienen las dos copias se guarda una
  sola vez; todo lo que el otro miembro hizo con él (fuentes, resaltados, evidencias, imágenes del
  trabajo) apunta al archivo de tu copia. Cada resaltado o evidencia nueva debe quedar sobre las
  mismas palabras en la lectura del archivo de tu copia: Folio la vuelve a colocar donde esas
  palabras aparecen una sola vez, y se detiene explicando el motivo si no es así.
- Las **sesiones de IA, ejecuciones de código, lecturas y exportaciones** solo se amplían: llegan
  con sus propias horas y autores, tal como se registraron (aunque el reloj de un equipo
  estuviera mal). Una sesión de IA borrada en una copia y continuada en la otra detiene la
  combinación: bórrala también en la otra copia, o abre el archivo como copia aparte.
- Los **conceptos, conexiones, afirmaciones, evidencias, fuentes, resaltados y notas** se unen por
  identidad. Si el mismo elemento cambió de forma distinta en las dos copias, se muestran las dos
  versiones y tú eliges. Si una copia quitó un elemento que la otra cambió, eliges entre
  conservarlo y quitarlo; lo que quitaste en tu copia es definitivo, así que sigue quitado y
  aparece en **Se queda como está en tu copia**.

Cada elección, cada archivo guardado una sola vez y cada resaltado vuelto a colocar quedan en el
registro firmado de la combinación y en el informe del grupo. Lo que Folio todavía no puede
combinar (por ejemplo, fuentes unidas en el Administrador de fuentes, ajustes o Folio Capture) se nombra,
con lo que puedes hacer.

## Claves y miembros que se van {#group-keys}

- **Clave nueva**: si alguien más pudo ver tu clave, crea una nueva; el registro anota el cambio y
  la clave anterior sigue siendo válida para lo que ya firmó.
- **Clave perdida**: en un equipo nuevo, registra que perdiste tu clave anterior.
- **Un miembro se fue**: regístralo, para que su parte siga siendo suya y el proyecto pueda
  continuar.

Las tres opciones están en la paleta de comandos (**Ctrl+K**; escribe «clave» o «miembro»).

## Historial de claves {#group-key-history}

El iniciador ↘ de **Revisar › Grupo** abre el diálogo Grupo. **Historial de claves** enumera cada
clave que tuvo cada miembro, tal como la da el registro: la clave con la que se unió, cada clave
nueva (firmada con la anterior y con la nueva), una clave sustituida sin la anterior (firmada solo
con la nueva, una declaración hasta que alguien la confirme), quién la confirmó y cuándo, y
cualquier ruptura de clave. Cada paso muestra sus huellas y qué clave lo firmó. Si un cambio no se
verifica, el registro se alteró fuera de Folio y el diálogo lo dice.

## Clave perdida sin nadie que la confirme {#key-breaks}

En un equipo nuevo, registra que perdiste tu clave anterior (**Revisar › Grupo**, «¿Perdiste el
equipo que usabas?»). Después:

- **Otro miembro** compara contigo en persona tu nueva huella y la confirma.
- **El docente** (si se añadió uno) la compara contigo y elige **Firmar una confirmación**. Te da
  un texto breve que empieza por `folio-confirm/1.`; pégalo en el campo de tu clave nueva, en el
  Historial de claves, y elige **Registrarla**. Folio lo comprueba con la clave del docente que
  consta en el registro.
- **¿No queda nadie?** Elige **Continuar con una clave nueva…** y explica qué pasó con la clave
  anterior. Folio registra una **ruptura de clave**. Tu trabajo posterior cuenta a tu nombre, con la
  ruptura indicada a su lado en las contribuciones, el informe de procedencia, la repetición y la
  vista general del docente. Nunca se oculta y no se puede eliminar.

## Problemas y soluciones {#problems-and-fixes}

Cada traspaso, importación o acción de clave que Folio rechazó en este equipo se guarda en
**Problemas y soluciones**, con el motivo en palabras sencillas y un siguiente paso como botón:
**Comparar huellas**, **Abrir como copia aparte…**, **Combinar copias…**, **Pegar una
confirmación…** o **Elegir el archivo de nuevo…**. Se guardan solo en este equipo, nunca en el
registro del proyecto: un archivo rechazado no cambió nada. Marca uno como **Resuelto** cuando lo
esté.

Cuando el paso sugerido funciona —combinas las copias, abres el archivo como copia aparte, recibes
el proyecto, se confirma la clave, escribes tu nombre, pasas el proyecto o importas el archivo—, los
problemas que responde se resuelven solos, marcados como **Resuelto** junto con lo que los resolvió.
Folio lo comprueba en ese momento, nunca vigilando en segundo plano.
