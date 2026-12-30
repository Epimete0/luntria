# Fragua 0.1.5 para Windows

> **Reemplazada por la 0.1.6.** Los puntos 11 y 12 comprobaban la gráfica con señales que no se han visto en Colab real, así que podían rechazar un modelo bien cargado. Qué cambió: [PLAN.md](PLAN.md).

Seguimiento de los 36 puntos de la [revisión anterior](REVISION-0.1.4.md). Esta entrega prioriza el apagado, el coste y las esperas. Las pruebas usaron servicios simulados, archivos sintéticos y un modelo local. No se conectó una cuenta real.

## Gasto y recuperación

| Puntos | Cambio comprobado | Límites |
| --- | --- | --- |
| 1, 2, 7 | Antes de pedir la máquina se registra su identificador, la gráfica y los límites. El arranque y la reparación comparten la hora original. El motor comprueba el proceso vigilante, su identidad, los límites y que tiene una dirección de apagado al iniciar. Si faltan garantías se solicita la baja. | El apagado depende de poder contactar con el proveedor. Si el equipo se corta antes de instalar el vigilante, la recuperación requiere que un cliente vuelva a consultar. |
| 3, 4, 5 | Se diferencia una desconexión de la baja. La ventana bloquea el encendido si desconoce el estado. Tras pedir la baja, se comprueba la lista de máquinas y se alerta si no hay confirmación. | Una desconexión total impide comprobar la baja. Conviene revisar Colab en ese caso. |
| 6, 7 | Se coordinan la ventana y el comando que comparten carpeta. La ventana permite apagar por separado las máquinas propias, conserva los cuadernos ajenos y se bloquea el cierre de sesión con máquinas propias encendidas. | El bloqueo es local al equipo y a la carpeta. |
| 8, 9, 10 | El seguimiento reintenta consultas sin volver a encargar trabajos. La ventana y el comando correlacionan las cargas y las piezas. La cancelación se atiende también durante la conexión. El plazo cuenta desde la primera consulta. | Una reparación o comprobación de baja en curso puede demorar el fin de la espera. |
| 26, 34 | Antes de crear una pieza se ven gráfica, límite y estimación o tarifa desconocida. Existe apagado opcional al guardar la pieza. La ventana recuerda hasta 40 sesiones con última tarea, tiempos y gasto aproximado acumulado. | El registro es parcial. Solo conoce lo observado en la ventana. El cobro real lo determina Colab. |

## Carga y respuesta

| Puntos | Cambio comprobado | Límites |
| --- | --- | --- |
| 11, 12 | Si se pidió GPU, se exige detectar la gráfica y verificar la carga de capas o el proceso de CUDA. La ventana intenta reutilizar y guardar la caché. El comando acepta `--esperar-cache` para esperar hasta un minuto con margen de apagado. | La caché se intenta recuperar en segundo plano. Falta medir su reutilización en dos máquinas reales. |
| 13, 14, 15 | Se verifica SHA-256, se detectan archivos parciales corruptos y se guardan comprobantes locales para evitar leer de nuevo archivos sanos. Las descargas por intervalos de 1 GiB o más usan bloques de 32 MiB. Se puede pedir una copia en Drive con el modelo ya activo sin reiniciar el servidor. | Drive sigue desactivado al inicio y debe estar montado. Una copia dañada en Drive no se sobrescribe automáticamente. Quedan pendientes la reparación explícita y la medición en Drive real. |
| 16, 17 | Se muestran perfiles. En T4 se prioriza Qwen3.5 9B cuando no hay elección previa compatible. La estimación de modelos externos incluye memoria de contexto y contempla ventanas menores. | La arquitectura y la memoria real disponible pueden cambiar la capacidad. |
| 18, 19, 20 | Se registran tiempos de carga y origen de caché. La ventana muestra la espera hasta el primer texto y los tokens por segundo. El resumen procesa bloques y el recuento del tramo reciente usa búsqueda binaria. El cliente omite el prefijo resumido si coincide con la copia local, la carga y el modo de razonamiento. Si el servidor lo pide, vuelve a enviar el historial completo una sola vez y únicamente antes de recibir salida. | Faltan métricas independientes de red y de resumen. Un resumen puede omitir hechos. El original permanece en el chat local. |

### Mediciones locales

Se alternaron tres arranques por motor, cada uno con tres preguntas de hasta 48 tokens de respuesta. Se usó el mismo Qwen3 0.6B Q8_0 ya descargado, con llama.cpp b13801 y Ubuntu en WSL. Referencia local conservada de la serie 0.1.3. No se midió un binario 0.1.4 ni el tiempo de descargar un modelo. El modo CPU del modelo de prueba usa hasta cuatro hilos, reduce el calentamiento a un token y detecta antes la disponibilidad del servidor.

| Mediana de la última comparación | Referencia | 0.1.5 |
| --- | ---: | ---: |
| Motor listo | 2,378 s | 2,153 s |
| Primer texto en los 9 mensajes | 0,568 s | 0,561 s |
| Primer texto del primer turno de cada arranque | 0,251 s | 0,332 s |
| Tokens por segundo | 20,81 | 21,84 |

Los tiempos varían con la carga del equipo. En una primera ronda, antes del ajuste de CPU y con compilaciones simultáneas, la candidata tardó 3,76 s frente a 2,76 s de referencia. La diferencia de 7 ms hasta el primer texto en la ronda final es demasiado pequeña para concluir que la espera haya mejorado. La mediana del primer mensaje de cada arranque fue peor. No extrapolar estos números a una T4.

La prueba `chat_payload_size` mide JSON de aplicación antes de codificarlo para Jupyter. Cada turno sintético anterior tiene 1.000 caracteres ASCII, el resumen tiene 300 y se conserva un turno nuevo. La reducción depende de la fracción ya resumida.

| Turnos anteriores | Envío completo | Con resumen validado |
| ---: | ---: | ---: |
| 100 | 104.332 bytes | 1.445 bytes |
| 500 | 515.932 bytes | 1.445 bytes |
| 1.000 | 1.030.433 bytes | 1.447 bytes |

## Uso diario y herramientas

| Puntos | Cambio comprobado | Límites |
| --- | --- | --- |
| 21, 22, 23 | Borradores locales separados, apertura resistente a lecturas atrasadas, índice en memoria de metadatos, listado y mensajes por tramos, búsqueda por título, cambio de nombre y exportación JSON. Se guardan avances durante la transmisión aproximadamente cada cinco segundos cuando llega texto. Se pueden copiar, continuar y regenerar respuestas sin perder el original. | El primer listado aún lee los archivos. Un abrupto cierre puede perder los últimos segundos. Un archivo ilegible queda fuera de la lista, sin reparación automática. |
| 24, 25 | Las credenciales nuevas o renovadas en Windows usan DPAPI. Se pueden borrar los registros de uso y piezas y la caché de CUDA. El comando permite chats aislados y persistentes. | Las credenciales antiguas se protegen cuando vuelven a guardarse. Los chats, la exportación y los borradores siguen siendo legibles en el perfil local. |
| 27, 28, 29 | Se comprueba la foto antes de encender. El verificador de STL rechaza caras degeneradas o duplicadas, valores no finitos y aristas que no tienen exactamente dos caras de sentido opuesto. Se recuerdan las últimas 12 piezas con rutas y medidas. El archivo puede localizarse aunque falle la vista 3D. | Anycubic Slicer Next informó una sola malla cerrada y cero aristas abiertas o compartidas por más de dos caras en los ejemplos de taza y dinosaurio. Quedan pendientes las autointersecciones y la impresión física. |
| 31, 32, 33 | La prueba de interfaz sigue el archivo indicado por el HTML compilado. Hay comprobación de versiones y un comando local para repetir las pruebas y calcular huellas. Se ampliaron avisos en español e inglés. | Quedan pendientes el historial Git, firma, instalación y actualización de la 0.1.5, las comprobaciones completas con lectores de pantalla y una entrega nueva de Linux. |
| 30, 35, 36 | Se mantienen Foto a STL y la línea de comandos actuales. | Nuevos tipos de plugin, servidor compatible con OpenAI, otros proveedores, permisos de carpetas, MCP, sincronización y Android corresponden a etapas de producto que no se han implementado. |

## Repetir la verificación

Las [instrucciones de desarrollo](DESARROLLO.md) describen el simulador. La prueba integrada local recorrió encendido, carga tras dos respuestas 502, recuperación de un 404 del canal, chat persistente de cuatro turnos, rechazo de un modelo distinto al solicitado, apagado y listado final vacío. No se usaron unidades de Colab.
