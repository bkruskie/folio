# El asistente {#the-assistant}

El asistente es un modelo de lenguaje que funciona en este equipo. Explica, compara y comprueba, a
partir de las fuentes de tu proyecto. Solo propone: nada de lo que dice cambia tu trabajo, tu
evidencia ni tus afirmaciones hasta que lo aceptas. Nunca tienes que usarlo.

## Qué puede hacer y qué no {#assistant}

![El panel del asistente con sus modos.](img/assistant-panel.webp)

**Puede**: decir qué sostienen tus fuentes y en qué discrepan, encontrar pasajes que respalden una
afirmación, explicar un concepto con palabras más sencillas, hacerte preguntas, señalar supuestos,
comentar la claridad de un texto y revisar tu trabajo guardado frente al encargo.

**No puede**: escribir tu trabajo por su cuenta, cambiar nada sin tu aprobación, conectarse a
internet ni saber nada de tus fuentes que no esté en ellas. Cuando no encuentra evidencia, lo dice.

Cada afirmación que hace lleva una etiqueta:

| Etiqueta | Significado |
|---|---|
| Documentado | Lo dice una fuente; se muestra el pasaje y Folio comprobó la cita palabra por palabra. |
| Interpretación | Una lectura de una fuente. |
| Síntesis | Sale de más de una fuente. |
| Inferencia | Se deduce de las fuentes, pero ninguna fuente lo dice. |
| Hipótesis | Una posibilidad que vale la pena comprobar. |
| Sin verificar | Folio no encontró nada que lo respalde. |

## Modos {#assistant-modes}

| Modo | Para qué |
|---|---|
| Investigación | Qué dicen tus fuentes y en qué discrepan. |
| Razonamiento | Supuestos, evidencia, qué se sigue de ella. |
| Escritura | Comentarios sobre la claridad y el argumento. |
| Cita | Qué pasajes respaldan una afirmación. |
| Aprendizaje | Explica y te hace preguntas. No ofrece sugerencias para pegar. |
| Revisión | Revisa tu trabajo guardado frente al encargo y tu evidencia. |

Una sugerencia que aceptas entra en el trabajo como una propuesta que todavía puedes editar; el
registro conserva lo que se sugirió, lo que aceptaste y cómo lo cambiaste.

## Modelos {#models}

![Modelos: los modelos de este equipo y para qué se usa cada uno.](img/assistant-models.webp)

Folio solo usa modelos de este equipo: su propio motor con un archivo de modelo (GGUF), u Ollama o
LM Studio funcionando en este equipo. Abre **Modelos** en el panel del asistente para añadir un
modelo, probarlo y elegir qué modelo hace cada cosa (respuestas, embeddings para encontrar pasajes,
visión). El panel muestra el tamaño de contexto del modelo y, cuando el motor los informa, los
tokens que usó cada respuesta. Una cifra que el motor no informa se muestra como no informada,
nunca estimada.

### Cuando no hay ningún modelo instalado {#no-model}

El panel del asistente dice que no hay ningún modelo configurado y qué hacer. Todo lo demás de Folio
funciona. Con el **aislamiento estricto** activado (la opción predeterminada), Folio se niega a
comunicarse con nada que no sea este equipo.

## El uso de IA en tu registro {#ai-record}

Cada sesión queda registrada: el modelo, su versión y sus ajustes, la hora, la pregunta, la
respuesta y lo que aceptaste, rechazaste o cambiaste. **Revisar › Declaración de uso de IA** lo
redacta para tu docente. Consulta [Tu registro](#your-record).
