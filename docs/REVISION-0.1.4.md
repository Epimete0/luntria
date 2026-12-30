# Fragua 0.1.4 · Revisión del 30 de diciembre de 2026

**Conclusión.** Fragua ya permite usar Colab desde Windows para conversar con modelos abiertos y crear un STL a partir de una foto. Para uso personal supervisado tiene un recorrido completo. Antes de dejarla trabajando sin supervisión, conviene corregir tres problemas de control del gasto. Puede mostrar un apagado sin haberlo confirmado, dar por vivo un temporizador detenido y ocultar una segunda máquina propia.

[Qué cambió](#cambios) · [Qué hace hoy](#funciones) · [Rendimiento](#rendimiento) · [Problemas y prioridades](#prioridades) · [Pruebas](#pruebas) · [Siguiente versión](#orden)

<a id="cambios"></a>

## 1. Qué cambió desde la 0.1.3

La versión del código, la propiedad de versión de `programa/Fragua.exe` y la salida de `programa/comando/fragua.exe --version` coinciden en **0.1.4**. También existe el instalador x64 con ese número. Se compararon archivos y contenido con la copia local de compilación de 0.1.3 y su copia de pruebas de interfaz. La carpeta del proyecto no tiene historial Git, por lo que la autoría de los cambios no puede determinarse por archivo.

| Cambio comprobado | Qué percibe la persona | Dónde está el cambio |
|---|---|---|
| Resúmenes incrementales | Al alargar un chat, el modelo resume los nuevos mensajes antiguos y añade ese texto al resumen que ya existía. Reduce el olvido provocado por reescribir todo cada vez. | [Motor Python](../remote/engine.py#L408) y [pruebas](../remote/test_engine.py#L390) |
| Compactación del resumen | Cuando el conjunto supera el menor de 2.048 tokens y un octavo de la ventana, el modelo vuelve a condensarlo. La instrucción pide hasta 300 palabras por parte, con un límite menor en modelos pequeños. Todavía puede perder información. | [Resumen y recorte](../remote/engine.py#L417) |
| Recuperación de cortes durante un trabajo | Mientras `fragua cargar` o `fragua usar` esperan el resultado, el comando avisa y vuelve a consultar tras errores de red o de tiempo de espera. En JSON emite `retrying`. Si agota los reintentos, recuerda el riesgo de gasto. | [Comando](../crates/cli/src/main.rs#L151), [motor Rust](../crates/core/src/lib.rs#L249) y [pruebas](../crates/core/tests/flow.rs#L403) |
| Versión y documentación | Las guías incorporan el comportamiento de reintento, los límites del chat y una cuarta prueba en T4. Se actualizó el empaquetado de Windows. | [Guía de agentes](../AGENTS.md) y [plan](PLAN.md) |

El intervalo de reintento es de 5 segundos después de cada fallo y el presupuesto nominal es de 3 minutos **desde el primer error registrado**. Una consulta puede consumir hasta 24 segundos. No es un plazo exacto desde que empieza el silencio. La medida tampoco cubre el envío inicial del trabajo, una respuesta de chat interrumpida o la interfaz de escritorio.

En los archivos comparados, React, el puente de Tauri, las pruebas de interfaz, el catálogo y el plugin siguen como en la 0.1.3. Las descargas paralelas, la caché CUDA, Drive opcional, los indicadores de velocidad y la reutilización de la sesión de chat ya existían. El motor nuevo se entrega a una máquina al prepararla. Una máquina abierta con una versión anterior puede seguir usando el programa anterior.

<a id="funciones"></a>

## 2. Qué hace la aplicación actualmente

| Área | Disponible hoy | Límites que importan |
|---|---|---|
| Cuenta | Importa el archivo de cliente de escritorio, abre el consentimiento de Google en el navegador y renueva la sesión. Español e inglés en la ventana. | La persona prepara su proyecto y autoriza el acceso a Colab. La app no configura el proyecto de Google por ella. |
| Máquinas | Consulta ofertas, muestra memoria y gasto estimado por hora, permite iniciar, cambiar de modelo, cancelar, apagar y reconocer cuadernos ajenos. | La estimación usa una tabla local. No es el saldo ni un límite monetario garantizado. Puede haber tarifas desconocidas. |
| Límites | En la ventana se eligen 30, 60, 120 o 240 minutos para el chat. La inactividad habitual es de 20 minutos. Foto a STL propone 45 minutos si arranca su propia máquina. El comando permite otros límites. | Cerrar la ventana permite elegir si se mantiene encendida. Descargar, preparar o generar puede contar como uso. El plazo absoluto es importante. |
| Modelos | Seis opciones integradas y búsqueda en Hugging Face por nombre, ruta, enlace o variante. Muestra licencia, estima memoria, maneja archivos divididos y guarda la selección localmente. | El formato debe ser compatible con llama.cpp. Hay repositorios privados o restringidos, modelos sin plantilla de chat y formatos no admitidos. La memoria es una estimación. |
| Carga | Instalación y descarga simultáneas, reanudación por bloques, comprobación SHA-256 de descargas nuevas, preparación con una respuesta real y reutilización del servidor sano. | La máquina guarda los GGUF hasta que falte espacio o se elimine. El PC intenta guardar instrucciones compiladas de CUDA. Esto no equivale a conservar los pesos en el PC. |
| Drive | Se puede solicitar por carga en la ventana o con `--drive`. Verifica la copia y puede volver a descargar si la copia es inválida. | Desactivado de inicio. Requiere que Drive ya exista en `/content/drive/MyDrive` en esa máquina. Fragua no lo monta. La copia en segundo plano se puede interrumpir. |
| Chat de escritorio | Texto progresivo, Markdown, razonamiento opcional según modelo, detener, recuperar una pregunta interrumpida, conservar texto parcial, abrir y eliminar chats, leerlos sin conexión y continuar con otro modelo. | La conversación completa se guarda localmente y se envía al entorno remoto al conversar. La ventana puede mostrar el resumen y avisar si se agotó el contexto. El razonamiento puede ser lento. |
| Automatización | El programa `fragua` expone estado, acceso, gráficas, modelos, búsquedas, encendido, carga, chat, plugins y apagado. Ofrece JSON por línea. | Cada `fragua chat` construye una sola pregunta. No continúa automáticamente el historial del escritorio. |
| Foto a STL | Acepta JPG, JPEG, PNG y WebP de hasta 30 MB. Recorta el objeto, estima su geometría, permite altura de 10 a 400 mm, intento y base plana. Guarda el STL, lo muestra en 3D y da medidas, volumen y avisos. | Requiere una gráfica compatible de al menos 15 GB según el catálogo. Sustituye al modelo del chat. La parte oculta es estimada. Falta impresión física de referencia. |
| Distribución | Windows portátil e instalador x64 0.1.4. Linux dispone de paquetes .deb y AppImage 0.1.0. | No se verificó de nuevo la instalación. El plan registra instaladores sin firma. Android está pospuesto. |

### Modelos incluidos

Datos de [models.json](../remote/models.json). La columna de memoria es el umbral que Fragua utiliza para ofrecer cada modelo. No representa una medición del consumo real.

| Modelo | Descarga aprox. | Memoria mínima en catálogo | Ventana de contexto | Evidencia disponible |
|---|---:|---:|---:|---|
| Qwen3 0.6B | 0,6 GB | Puede usar CPU | 8.192 | Pruebas previas con CPU y T4 |
| Qwen3.5 9B | 6,0 GB | 15 GB | 16.384 | Referencia de las pruebas en T4 |
| Gemma 4 12B | 7,1 GB | 15 GB | 16.384 | Pendiente de validar en la gráfica |
| gpt-oss 20B | 11,6 GB | 15 GB | 16.384 | Pendiente de validar en la gráfica |
| Qwen3.6 27B | 16,8 GB | 22 GB | 16.384 | Pendiente de validar en la gráfica |
| Qwen3.6 35B | 22,1 GB | 40 GB | 65.536 | Pendiente de validar en la gráfica |

**Una decisión que influye en la espera.** En un perfil limpio con T4, la ventana eligió gpt-oss 20B, de 11,6 GB, por ser el último modelo integrado que cabe. Qwen3.5 9B, de 6 GB, tiene más evidencia de uso real en este proyecto. Propongo ofrecerlo inicialmente en T4, respetar la elección anterior y permitir ordenar por rapidez o por capacidad. No se midió cuál de los dos genera más tokens por segundo en igualdad de condiciones.

<a id="rendimiento"></a>

## 3. Qué sabemos de la velocidad

Las cifras siguientes proceden de los [ensayos anteriores del proyecto](PLAN.md). La revisión del 30 de diciembre usó pruebas locales, sin Colab real.

| Pregunta | Evidencia | Interpretación |
|---|---|---|
| ¿Cuánto tarda en arrancar una T4 nueva? | La cuarta prueba con 0.1.2 y Qwen3.5 9B registró unos 6 min 30 s hasta estar listo. Encendido 13 s, descarga 85 s, carga y preparación 287 s. | Los tiempos son aproximados. Se atribuyeron unos 260 s a compilar instrucciones de la gráfica. Ahí está la mayor oportunidad de ahorro. |
| ¿Cuánto aportó restaurar CUDA? | En la misma T4, restaurar manualmente tomó 2 s y cargar y preparar tomó 31 s. | Esa fase pasó de 287 a 33 s, unos 254 s menos. Falta demostrar el ahorro entre dos máquinas con la caché automática. No incluye encender ni descargar. |
| ¿A qué velocidad responde? | Un ensayo anterior en T4 registró unos 20 tokens/s con Qwen3.5 9B. Otro anotó 3,3 s para el primer mensaje. | Son pruebas distintas. No hay una medición posterior equivalente que demuestre más velocidad de generación en 0.1.4. |
| ¿Qué mejoró en CPU? | En la comparación de 0.1.2 y 0.1.3 con el modelo pequeño descargado, la mediana de carga fue de 3,60 a 1,79 s. El primer texto de los nueve mensajes pasó de 0,68 a 0,74 s. | La carga mejoró. La espera a lo largo de una conversación no mejoró de forma uniforme. |
| ¿Qué aporta el resumen nuevo? | En dos ensayos del método incremental, el segundo resumen retuvo 15 y 17 de 18 datos, frente a 11 y 13 con el anterior. La segunda ronda duró 37–41 s con el método incremental. | Se ensayó el método antes de integrarlo. La calidad cuando se vuelve a comprimir el conjunto sigue sin cuantificarse. |
| ¿Qué tarda la pieza 3D? | La prueba anterior en T4 registró alrededor de 3 min por pieza y otros 2 min 18 s para instalar y descargar 8 GB la primera vez. | El tiempo de conversión, la descarga y el resultado físico deben evaluarse por separado. |

**Cómo medir la siguiente mejora.** Separar tiempo total hasta listo, descarga, restauración, inicio del servidor, preparación, primer texto útil y tokens por segundo. Comparar la misma revisión de Qwen3.5 9B, mismas preguntas, mismo modo de razonamiento y mismo contexto. Distinguir máquina nueva sin caché, segunda carga en la misma máquina y máquina nueva con caché compatible. Registrar tiempos individuales, medianas, transferencias fallidas y gasto estimado. Evaluar Drive aparte. Una comparación con GPU requiere autorización específica antes de consumir unidades.

<a id="prioridades"></a>

## 4. Problemas y mejoras, uno por uno

**Reproducido** significa que se observó el comportamiento con datos de prueba, una máquina simulada o un archivo de ejemplo. **Código** señala una ruta presente en la implementación cuyo impacto real puede depender del entorno. **Pendiente** identifica una función o medición que falta. Las prioridades son una recomendación de esta revisión.

### P0 · Evitar gasto inadvertido

| N.º | Hallazgo y evidencia | Corrección y condición de aceptación |
|---|---|---|
| 1 | **Reproducido. Temporizador sin vigilante.** Con el proceso simulado como muerto y un archivo de límites válido, el estado anunció casi 20 min sin verificar el proceso. Un archivo incompleto provocó un error. [Estado](../remote/engine.py#L218) y [reparación](../crates/core/src/lib.rs#L226). | Comprobar que el proceso es el vigilante correcto y sigue respondiendo. Si falla, recuperar el plazo original o apagar y confirmar. Nunca mostrar una cuenta atrás basándose solo en un archivo. |
| 2 | **Código. La reparación puede ampliar el límite.** Si faltan los datos de protección, se recurre a [20 min de inactividad y 120 de máximo](../crates/core/src/engine.rs#L33). El usuario pudo haber elegido 30 o 60 minutos. | Conservar la hora límite al iniciar. Simular pérdida del archivo tras 25 min de una sesión de 30 y verificar que quedan como máximo 5 min. Si se desconoce el plazo, fallar de forma conservadora. |
| 3 | **Reproducido. Pérdida del canal confundida con apagado.** Una respuesta 404 del canal de Jupyter produjo `machine_gone` mientras el listado mantenía la máquina. La consulta siguiente volvió a dar listo. En otra prueba de la interfaz, ese error ocultó el botón Apagar. [Clasificación de errores](../crates/core/src/kernel.rs#L28) y [ventana](../app/src/main.tsx#L65). | Distinguir un error del canal de una baja confirmada. Volver a consultar el estado de la máquina, renovar el enlace cuando proceda y conservar la opción de apagar mientras haya incertidumbre. |
| 4 | **Reproducido. Estado inicial desconocido.** Al fallar la primera consulta, la cabecera anunció «Apagada» y se habilitó Encender. El motor vuelve a consultar antes de crear, lo que reduce el riesgo. [Consulta inicial](../app/src/main.tsx#L73). | Mostrar «Estado sin confirmar», reintentar y ofrecer una acción manual. Habilitar el encendido cuando la consulta termine correctamente. |
| 5 | **Reproducido en un supuesto de borrado diferido.** Un servidor de prueba aceptó la solicitud y demoró tres segundos la baja. El comando anunció una máquina apagada mientras el listado aún la incluía. [Cliente Colab](../crates/core/src/colab.rs#L106). | Mantener «Apagando» hasta verificar la ausencia. Si vence el plazo de comprobación, avisar y permitir reintentar. Se ensayó el supuesto localmente, sin afirmar que Google responda así en cada baja. |
| 6 | **Reproducido. Dos máquinas propias.** Al recibir dos máquinas de Fragua, la ventana mostró solamente la primera. El bloqueo de arranques opera dentro de un proceso. [Selección](../app/src/main.tsx#L73) y [arranque](../crates/core/src/lib.rs#L100). | Mostrar todas las máquinas propias y permitir apagarlas individualmente. Coordinar la ventana y el comando para evitar duplicados. Preservar siempre los cuadernos ajenos. |
| 7 | **Código. Interrupción durante el encendido.** Si el equipo se interrumpe entre crear la máquina e instalar la protección, la recuperación depende de que un cliente vuelva a consultar. El comando también permite cerrar sesión con una máquina activa. [Arranque](../crates/core/src/lib.rs#L100) y [salida](../crates/cli/src/main.rs#L214). | Registrar el arranque pendiente antes de crear la máquina, reconciliar al volver y advertir antes de cerrar sesión. Evaluar un plazo independiente del equipo cuando el proveedor lo permita. |

### P1 · Fiabilidad de los trabajos y tiempos de espera

| N.º | Hallazgo y evidencia | Corrección y condición de aceptación |
|---|---|---|
| 8 | **Reproducido. La ventana interrumpe cargas recuperables.** Tras despachar correctamente el trabajo, un solo error en la primera consulta produjo una petición de apagado. El sondeo posterior tolera dos fallos consecutivos. [Inicio](../app/src/main.tsx#L218), [sondeo](../app/src/main.tsx#L145) y [Tauri](../app/src-tauri/src/lib.rs#L126). | Compartir el seguimiento acotado del comando, mostrar «Reconectando» y mantener Cancelar y apagar. Reintentar consultas, nunca duplicar trabajos. Un fallo definitivo en una máquina nueva debe seguir activando su apagado. |
| 9 | **Reproducido. Se acepta el trabajo equivocado.** El simulador respondió listo con otro modelo y `cargar prueba` terminó con éxito. El seguimiento también acepta un resultado terminado sin cotejar el identificador de trabajo. [Seguimiento](../crates/cli/src/main.rs#L151). | Identificar cada carga y cada tarea. Un cambio desde otro cliente debe indicar que se sustituyó el trabajo. Nunca guardar la pieza de otra tarea bajo el nombre actual. |
| 10 | **Código. Duración de la recuperación.** Los tres minutos se cuentan después del primer error y las consultas pueden acabar después del límite. Una respuesta 401, 403 o 404 del canal se trata por otra vía. [Reintentos](../crates/core/src/lib.rs#L249). | Medir el plazo total con un reloj monotónico, diferenciar fallos recuperables y ofrecer cancelación inmediata. Probar silencios continuos, no solo errores rápidos. |
| 11 | **Reproducido con detección simulada.** Si la herramienta de detección de NVIDIA falla, el motor puede escoger CPU incluso en una máquina pedida con GPU. [Detección](../remote/engine.py#L64) y [selección](../remote/engine.py#L760). | Contrastar la gráfica solicitada con la detectada y el uso efectivo del acelerador. Si se solicitó GPU, reintentar y avisar antes de continuar en CPU. Mantener el uso voluntario de CPU. |
| 12 | **Código. La caché puede llegar tarde.** El servidor comprueba la restauración al terminar la descarga. Publica listo antes de empaquetar la nueva caché. El comando puede salir sin guardarla. [Motor](../remote/engine.py#L805) y [caché local](../crates/core/src/cache.rs#L43). | Informar si se encontró, transfirió, restauró o descartó la caché, con su causa y duración. Dar al comando una vía de guardado verificable. Medir en dos máquinas distintas. |
| 13 | **Reproducido. Archivo existente sin verificar.** Una copia incompleta bajo el nombre final fue aceptada por `fetch` aunque se proporcionó la huella correcta de otro contenido. Aplanar subcarpetas también puede producir nombres coincidentes. [Descarga](../remote/engine.py#L622) y [rutas](../remote/engine.py#L771). | Identificar los archivos por revisión, ruta y huella. Registrar la verificación y revalidar si cambian tamaño o metadatos. Evitar volver a calcular varios GB en cada carga sana. |
| 14 | **Reproducido. Cambiar solo Drive reinicia el servidor.** El comando compara la descripción completa del modelo, incluida esa preferencia. [Carga](../remote/engine.py#L193). | Separar los parámetros de inferencia de los de almacenamiento. Poder guardar una copia de un modelo ya cargado sin detenerlo. |
| 15 | **Pendiente. Drive de extremo a extremo.** Su casilla no monta la unidad. Si una copia ya existe pero está dañada, se vuelve a descargar y la copia dañada permanece. [Copias](../remote/engine.py#L722). | Mostrar disponibilidad y espacio, distinguir copia fallida de descarga fallida y ofrecer reparar la copia con autorización. Comparar tiempos antes de recomendar su uso. Mantenerlo desactivado de inicio. |
| 16 | **Reproducido. Modelo inicial pesado.** La selección automática de la T4 favorece al último modelo compatible, incluso si faltan pruebas de rendimiento. [Selector](../app/src/main.tsx#L545). | Mostrar descarga, memoria, contexto y evidencia por modelo. Permitir ordenar por rapidez y calidad, con una recomendación conservadora y explícita. |
| 17 | **Código. Memoria estimada por tamaño.** La estimación de modelos externos aplica un margen fijo. [Cálculo](../crates/core/src/models.rs#L59) y [búsqueda](../crates/core/src/hub.rs#L124). | Considerar contexto y memoria disponible. Distinguir «estimado» de «probado». Proponer una versión menor o un contexto menor si falta memoria. |
| 18 | **Pendiente. Medir el recorrido completo.** La prueba de CPU usa un modelo pequeño descargado. En pantalla solo se ve el desglose de carga con un chat vacío. [Prueba](../dev/bench.py) y [chat](../app/src/main.tsx#L661). | Añadir una vista de diagnóstico por sesión con descarga, preparación, espera de red, lectura del contexto, resumen y generación. Conservar métricas sin registrar el contenido de las conversaciones. |

### P1–P2 · Calidad de conversación, datos personales y uso diario

| N.º | Hallazgo y evidencia | Corrección y condición de aceptación |
|---|---|---|
| 19 | **Reproducido. Pérdida de datos recientes al reducir contexto.** Con un resumen anterior de 900 palabras y una ventana simulada de 1.000 tokens, el texto nuevo quedó fuera de la entrada que se volvió a resumir. [Recorte y resumen](../remote/engine.py#L417). | Condensar por bloques antes de combinar. Probar hechos antiguos y recientes, correcciones de fecha, cifras y nombres al cambiar de modelo. Conservar el historial local íntegro. |
| 20 | **Código. El historial completo sigue viajando.** Se serializan todos los turnos antes de aplicar el resumen en la máquina. Durante el resumen se pide un recuento por mensaje antiguo. [Envío](../crates/core/src/engine.rs#L174) y [recuento](../remote/engine.py#L417). | Enviar resumen y tramo reciente cuando el prefijo ya fue validado. Recuperar el texto completo si cambia el contexto o se necesita. Medir bytes y tiempo con 100, 500 y 1.000 turnos. |
| 21 | **Reproducido. Borradores y cambios rápidos.** Al cambiar de chat se vacía el borrador. Si se abre X y luego Y, una lectura tardía de X puede sustituir a Y. [Apertura](../app/src/main.tsx#L258). | Conservar borradores por chat, invalidar lecturas atrasadas y verificar que escribir después de cambiar de conversación nunca guarda texto en otra. |
| 22 | **Código. Historial cada vez más costoso.** Al refrescar la lista, se leen y procesan las conversaciones completas. El chat monta todos sus mensajes. [Historial](../crates/core/src/chats.rs#L50) y [pantalla](../app/src/main.tsx#L673). | Indexar metadatos y paginar los mensajes. Añadir búsqueda, cambio de nombre, exportación y recuperación de archivos dañados. Probar un historial grande sin retrasar la escritura. |
| 23 | **Código. Interrupción brusca.** El guardado parcial ocurre cuando la transmisión retorna. Un cierre inesperado durante la generación puede perder el turno todavía en memoria. [Guardado](../crates/core/src/chats.rs#L79). | Guardar borradores y avances periódicos de forma atómica. Al volver, identificar respuestas incompletas. Permitir copiar, continuar o regenerar sin duplicar el chat. |
| 24 | **Código. Privacidad y sesión.** La sesión persiste en archivos locales. El historial y los resúmenes son legibles en el perfil local. [Autenticación](../crates/core/src/auth.rs#L212) y [almacenamiento](../crates/core/src/store.rs). | Pasar credenciales al almacén del sistema. Explicar qué se guarda localmente, qué se envía al conversar y qué queda en Drive. Añadir controles de retención, exportación y eliminación de caché. |
| 25 | **Código. Comando y escritorio tienen distinta memoria.** El comando envía un único turno. La ventana gestiona chats persistentes. [Comando](../crates/cli/src/main.rs#L371). | Mantener el modo de pregunta aislada y permitir continuar explícitamente un chat por identificador. Documentar los campos de progreso, terminación parcial y error para agentes. |

### P1–P2 · Foto a STL y ampliación de herramientas

| N.º | Hallazgo y evidencia | Corrección y condición de aceptación |
|---|---|---|
| 26 | **Reproducido. Encendido sin información suficiente.** Con una H100 simulada de tarifa desconocida, el botón de creación se habilitó sin mostrar la gráfica, el límite de 45 min ni la incertidumbre del gasto. Si no hay oferta compatible, el botón queda inactivo sin explicación. [Herramienta](../app/src/tool.tsx#L167) y [tarifas](../crates/core/src/spend.rs#L14). | Mostrar siempre gráfica, plazo y tarifa o «coste desconocido». Permitir volver a consultar. Hacer explícito el gasto antes de pedir una máquina. |
| 27 | **Reproducido. Comprobación incompleta del STL.** Dos tetraedros con una arista común de cuatro caras pasan la función `closed`. Compara sentidos opuestos, pero no exige exactamente dos caras por arista. [Verificador](../plugins/foto-a-stl/program.py#L292). | Exigir dos incidencias y sentidos opuestos, detectar degeneraciones y mantener pruebas de geometría problemática. Verificar el STL final en un laminador y realizar una impresión de referencia. |
| 28 | **Código. Validación de entrada.** Antes de encender, la ventana revisa tamaño y extensión. Una imagen corrupta con extensión permitida puede fallar después. [Selección de foto](../app/src/tool.tsx#L62). | Decodificar y comprobar dimensiones localmente antes de iniciar. Mostrar una guía para objetos enteros e iluminados y avisar de que se estima la geometría oculta. |
| 29 | **Código. Recuperación de resultados.** Se recuerda la última pieza en la ventana y la última ruta en el puente. Los archivos guardados permanecen en disco. Si WebGL no está disponible, el visor termina sin explicación. [Guardado](../app/src-tauri/src/lib.rs#L178) y [visor](../app/src/viewer.tsx#L35). | Historial de piezas con parámetros, medidas, avisos y ruta. Si falla la vista 3D, ofrecer abrir el archivo. Permitir reanudar el modelo anterior sin encender otra máquina. |
| 30 | **Pendiente. Nuevos plugins.** El único integrado es Foto a STL. Añadir uno implica recompilar y la ventana espera una salida STL. [Registro](../crates/core/src/plugins.rs#L78). | Separar la presentación por tipo de resultado antes de añadir imágenes o renders de Blender. Asociar entradas, salidas y reintentos a cada tarea. |

### P2–P3 · Distribución y siguientes funciones

| N.º | Pendiente | Recomendación |
|---|---|---|
| 31 | **Trazabilidad entre colaboradores.** Esta carpeta carece de historial Git. Hay varios instaladores y archivos de interfaz de compilaciones antiguas en `app/dist/assets`. La prueba selecciona el primer JavaScript que coincide con el patrón. | Versionar el código, etiquetar entregas, conservar huellas de los binarios y limpiar el directorio de compilación antes de probar. Leer la referencia de `index.html` en las pruebas. |
| 32 | **Windows y Linux.** Los paquetes divergen. Falta comprobar un flujo conectado completo en Linux de escritorio. | Automatizar compilación y pruebas en ambos sistemas, revisar la firma y verificar instalación, actualización, conservación de chats y desinstalación. |
| 33 | **Primer uso, mensajes y accesibilidad.** Configurar Google exige varios pasos manuales. Algunos errores técnicos pueden aparecer sin traducción. | Guía ilustrada, diagnóstico por etapa, errores accionables en ambos idiomas y pruebas con teclado, lector de pantalla, alto contraste y ventana estrecha. |
| 34 | **Control personal del gasto.** La app muestra estimaciones de la sesión. | Añadir historial local por modelo y tarea, aviso al acercarse al plazo, estimación por sesión y un modo opcional de apagar al terminar el trabajo. No presentar una estimación como saldo real. |
| 35 | **Uso desde otras aplicaciones.** El servidor de inferencia funciona en la máquina remota. Aún falta el servicio local compatible con OpenAI previsto en el plan. | Diseñar una interfaz restringida al equipo, cancelación, límites y autorización explícita de cualquier consumo. Después evaluar otro proveedor con clave propia cuando la máquina esté apagada. |
| 36 | **Archivos, automatización y móvil.** Falta el acceso controlado a carpetas, herramientas MCP, historial entre equipos y Android. | Conservar la decisión de posponer Android. Definir permisos por carpeta y aprobación de escrituras antes de conectar herramientas. Dejar la sincronización como opción separada. |

<a id="pruebas"></a>

## 5. Qué se comprobó en esta revisión

| Prueba | Resultado |
|---|---|
| `cargo test --workspace` con dependencias locales | 31 aprobadas, incluidas 24 de integración |
| `cargo clippy --workspace --all-targets -- -D warnings` | Correcto |
| `python remote/test_engine.py` | 35 aprobadas |
| `python plugins/foto-a-stl/test_program.py` | 14 aprobadas. Hubo avisos de obsolescencia de NumPy emitidos por scikit-image |
| `npm test` en una copia temporal de la app con las mismas fuentes | Compilación de producción mediante `npm run build` y 13 pruebas aprobadas |
| **Total de pruebas de las suites** | **93 aprobadas**. Los escenarios de diagnóstico adicionales no se incluyen en esta cifra |

**Comprobaciones adicionales.** Se compiló el comando de desarrollo y se hizo funcionar contra [el simulador](../dev/fake-colab.mjs) y un Jupyter simulado. Tras dos errores 502 consecutivos emitió un aviso y siguió. Se inyectaron también una identidad de modelo distinta, un 404 temporal del canal y una baja diferida en una copia temporal del simulador. Ambos recorridos terminaron con cero máquinas simuladas. La interfaz compilada se ejercitó con un puente de Tauri en memoria y el motor con datos sintéticos. Estos casos adicionales aún deben incorporarse a las suites permanentes.

Se revisaron los dos archivos de ejemplo contando de forma independiente los triángulos que comparten cada arista.

| Archivo | Triángulos | Dimensiones en mm | Resultado |
|---|---:|---|---|
| [Dinosaurio](images/stl-es.png) | 73.924 | 39,00 × 93,12 × 80,00 | Todas las aristas tienen dos caras |
| Taza | 57.646 | 67,11 × 67,27 × 40,00 | Todas las aristas tienen dos caras |

La prueba con dos tetraedros se dirigió al verificador final por separado. No demuestra que el generador produzca ese defecto en todas las piezas. No se imprimió ni se generó una pieza nueva.

**Alcance.** No se accedió a archivos personales de autenticación, no se activó una GPU y no se conectó Drive. No se volvió a instalar la aplicación ni se midió una nueva sesión en Colab. Las comprobaciones de la ventana se hicieron sobre la interfaz compilada con servicios simulados. Se actualizaron documentos. El código, los ejecutables y la configuración de la aplicación quedaron intactos.

<a id="orden"></a>

## 6. Orden de ejecución recomendado

1. **Primera entrega de fiabilidad.** Resolver los puntos 1 a 9 y 26. Antes de aprobarla, cortar la red mientras arranca, trabaja y se apaga. Comprobar el plazo original, la recuperación del vigilante, la identidad de cada trabajo y que una máquina ajena siga intacta.
2. **Segunda entrega de rendimiento.** Resolver los puntos 10 a 18 y 20. Medir la caché automática entre máquinas antes de atribuirle un ahorro. Si el controlador no la reutiliza, evaluar una compilación de llama.cpp específica para las gráficas más utilizadas y medirla frente a la versión fijada.
3. **Tercera entrega de uso diario.** Priorizar los puntos 19, 21 a 25 y 27 a 29. Probar conversaciones con correcciones y cambios de modelo, proteger la sesión y validar las piezas físicas. Integrar control de versiones y pruebas continuas desde el principio.
4. **Expansión.** Tras estabilizar los flujos anteriores, decidir si aporta más valor la interfaz local para otras apps, un proveedor alternativo, nuevas herramientas o el teléfono. El [plan de producto](PLAN.md) conserva las etapas y decisiones anteriores.
