# Descarga de GGUF y persistencia

## Qué impide el arranque en un minuto

En la [comparación en T4 con Qwen3.5 9B y visión](MOTOR.md#comparación-en-dos-t4-reales), el nativo tardó 161,473 s desde encender hasta estar listo. Se prepararon los pesos en 113,354 s y se instaló el motor con CUDA en 51,037 s. Los trabajos se solaparon. La prueba posterior con CPU de Colab aísla la preparación de los pesos.

El 30-12-2026 comprobamos por HTTP los tamaños de los dos archivos de [la revisión utilizada](https://huggingface.co/unsloth/Qwen3.5-9B-GGUF/tree/3885219b6810b007914f3a7950a8d1b469d598a5). El GGUF UD-Q4_K_XL tiene 5.966.095.584 bytes y el proyector F16 tiene 918.166.080. En las dos T4 se prepararon a 63,95 y 60,73 MB/s efectivos en conjunto. MB/s usa unidades decimales.

| Escenario calculado a partir del nativo | Resultado aproximado |
| --- | ---: |
| Tiempo ajeno a descarga e instalación, 161,473 − 113,38 | 48,093 s |
| Tiempo disponible para completar **ambas** tareas en paralelo | 11,907 s |
| Velocidad efectiva requerida para los 6.884.261.664 bytes en ese plazo | 578,2 MB/s |
| Arranque si los pesos fuesen instantáneos y la instalación siguiera igual | 99,13 s |
| Arranque si se ocultase todo el tiempo del proyector sin afectar al GGUF | 139,64 s |

Son presupuestos condicionales. Una transferencia más rápida puede competir por CPU, disco o red con la instalación. El paquete nativo del ensayo se subió por Jupyter. Aún falta medir su distribución. Para alcanzar el minuto también habrá que reducir la instalación o solaparla con otras fases. La comparación debe terminar con el modelo solicitado listo, incluida la visión cuando corresponda.

## Dónde se va el tiempo

[El motor](../remote/engine.py) reutiliza primero archivos verificados de la máquina. Con Drive elegido y ya montado, puede recuperar una copia comprobada por SHA-256. Si necesita la red, descarga los archivos de la revisión fijada uno detrás de otro. El proyector espera al GGUF y cada parte de un GGUF dividido espera a la anterior.

Para un archivo grande hay una petición inicial abierta. Si recibe un intervalo correcto y quedan al menos 256 MiB, cierra esa respuesta y trabaja con tres rangos simultáneos. Cada rango vuelve a la ruta del repositorio. Los bloques son de 32 MiB a partir de 1 GiB restante y de 8 MiB por debajo. Para este ejemplo en frío se calculan 178 y 110 rangos más dos consultas iniciales. Son 290 peticiones a la ruta de resolución antes de redirecciones, suponiendo respuestas válidas sin reintentos. No se registró el número real en las T4 anteriores.

El orden de escritura permite reanudar un prefijo continuo y calcular el SHA-256 mientras se escribe. Si los intervalos fallan, queda la descarga secuencial reanudable. Hay que conservar esta garantía y validar el contenido final antes de abrirlo. [HTTP admite que el servidor ignore un rango](https://www.rfc-editor.org/rfc/rfc9110.html#section-14.2). [Hugging Face aplica cuotas a las resoluciones](https://huggingface.co/docs/hub/rate-limits), relevantes en máquinas con IP compartida.

## Muestras reales desde el equipo

Se comprobó la respuesta 206 y el intervalo exacto para los dos archivos. Se leyeron cuatro veces los primeros 24 MiB del GGUF y 6 MiB del proyector, en orden A, B, B, A. Se comprobó la igualdad de las huellas de cada prefijo entre pasadas. Se descartaron los bytes sin ejecutar ningún modelo. Las huellas parciales solo demuestran igualdad de las muestras. Para utilizar el modelo se exige la huella del archivo completo.

| Estrategia de muestreo | Primera lectura | Segunda lectura | Media |
| --- | ---: | ---: | ---: |
| A. Tres rangos de 8 MiB y después tres de 2 MiB | 34,353 s | 30,216 s | 32,285 s |
| B. Tres rangos de 8 MiB y uno de 6 MiB a la vez | 30,769 s | 28,992 s | 29,881 s |

La media bajó un 7,4 %. Las mediciones se solapan. Se cambiaron a la vez el tamaño de los rangos y el solapamiento de los archivos. La muestra no reproduce el tamaño completo, el disco, las solicitudes iniciales ni la red de Colab. Con dos lecturas por variante no se puede inferir la ventaja para una T4.

## Experimento reproducible sin internet

Ejecutar `python dev/bench_weights.py` desde la raíz. [El medidor](../dev/bench_weights.py) usa el código de descarga y verificación con un servidor simulado en memoria, datos aleatorios y directorios temporales. Reduce tamaños y bloques a escala 1/64, unos 102,58 MiB en total, conservando el número de peticiones. Se cambió el orden entre tres pasadas. La tabla recoge medianas en segundos del 30-12-2026.

| Estrategia | Peticiones | 15 ms por petición y 32 MiB/s por conexión | 2 ms por petición y 48 MiB/s compartidos |
| --- | ---: | ---: | ---: |
| Actual, archivos sucesivos | 290 | 2,834 | 2,200 |
| Dos archivos a la vez, tres rangos cada uno | 290 | 2,117 | 2,152 |
| Igual con bloques de 32 MiB para ambos | 208 | 2,059 | 2,152 |
| Seis trabajadores compartidos, hasta seis rangos pendientes por archivo | 208 | 1,190 | 2,150 |

El último caso mejora un 58,0 % cuando cada conexión tiene su propio límite y un 2,3 % cuando se comparte la capacidad. Los límites son supuestos de laboratorio. No multiplicar los tiempos por 64. El ensayo incluye escritura y SHA-256, sin TLS, redirecciones ni instalación simultánea. El mismo ensayo restauró los dos archivos desde una carpeta local en 0,433 s y los reutilizó en la misma máquina en 0,018 s, en una pasada sin red. **La carpeta temporal no mide el rendimiento de Google Drive.**

## Comparación con archivos completos en CPU de Colab

El 30-12-2026 se usó una sola CPU estándar de Colab, sin acelerador, Python 3.13.18 y sin Drive. Se probaron en orden fijo HTTP actual, HTTP optimizado y Xet. Cada método empezó en un directorio temporal vacío y verificó los mismos dos SHA-256 de [Qwen3.5 9B y su proyector](../remote/models.json). Se borró cada copia antes del método siguiente. Se midió con reloj monotónico dentro de la máquina, sin arrancar llama.cpp ni ejecutar inferencia.

| Método | GGUF verificado | Proyector verificado | Ambos verificados | Con instalación del cliente |
| --- | ---: | ---: | ---: | ---: |
| HTTP actual | 71,169 s | 16,500 s | 87,673 s | 87,673 s |
| HTTP optimizado | 71,921 s | 16,691 s | **71,923 s** | **71,923 s** |
| Xet adaptativo | 84,223 s | 19,674 s | 84,225 s | 87,028 s |

En HTTP se calculó el SHA-256 durante la escritura. Se contaron llamadas a la URL de resolución, sin contar redirecciones internas. La ruta actual hizo 179 + 111 llamadas y procesó un archivo tras otro. La optimizada hizo 179 + 29, con dos archivos simultáneos, seis trabajadores compartidos para rangos y bloques de 32 MiB. El GGUF tardó 0,752 s más. El solapamiento del proyector explica el ahorro conjunto de **15,750 s (18,0 %)**. Queda por comprobar si bastaría con menos trabajadores.

Se instalaron `huggingface-hub==0.36.0` y `hf-xet==1.8.2` en una carpeta aislada con ruedas fijadas por SHA-256. Se usaron las dependencias auxiliares presentes en la imagen de Colab. La preparación e importación tardaron 2,803 s. Se confirmó que ambas llamadas completaron la ruta Xet y se bloqueó el respaldo HTTP del cliente. Se usó una caché nueva sin credenciales del Hub.

Xet entregó el GGUF en 42,392 s y el proyector en 5,004 s. Leer y comprobar los archivos después añadió 41,831 s y 14,669 s respectivamente a cada tarea. La verificación del proyector se solapó con la descarga del GGUF. Los tiempos de entrega de Xet no son comparables por sí solos con los tiempos HTTP, que ya incluyen la comprobación. No se aisló cuánto correspondió a lectura, CPU o contención.

La CPU se apagó y se confirmó la baja en 259,980 s desde la solicitud de encendido. Una consulta posterior devolvió cero máquinas. Una pasada por método en la misma máquina no controla la variación de red ni las cachés intermedias. No se midieron el pico de RAM, las solicitudes internas de Xet ni la carga del modelo. Estos resultados no predicen tiempos de GPU.

## Decisión y alternativas

- **Primera descarga.** La primera opción para seguir probando es HTTP con una cola común de seis trabajadores y dos archivos activos. Cuando termina el pequeño, el grande aprovecha los trabajadores libres. El prototipo vive en el medidor. Se mantiene el comportamiento normal de la aplicación. Antes de integrarlo, limitar también la memoria de bloques terminados en espera (dos ventanas de seis por 32 MiB pueden retener 384 MiB de datos), serializar el progreso y cancelar pendientes ante error. Reducir concurrencia ante saturación o 429 y respetar la espera del servidor. Incluir las consultas iniciales en el presupuesto. Mantener el orden de las partes aunque terminen desordenadas.
- **Xet como segundo candidato.** [El cliente oficial](https://huggingface.co/docs/hub/xet/using-xet-storage) ajusta la concurrencia y [reconstruye archivos a partir de bloques](https://huggingface.co/docs/xet/download-protocol). Se probó el modo adaptativo. El modo de alto rendimiento compite por CPU, RAM y red con la instalación. [La variable antigua de rangos ya no controla la concurrencia](https://huggingface.co/docs/huggingface_hub/en/package_reference/environment_variables). Antes de añadir una dependencia nativa conviene investigar si se puede verificar el flujo en orden sin releer todo el archivo y sin perder el SHA-256 fijado. Mantener HTTP disponible.
- **Repeticiones.** Reutilizar la máquina si ya está activa y autorizada, sin ampliar su plazo. Si se destruye, solo persisten las copias externas. Comparar la copia verificada de Drive con red en otra máquina cuando la persona ya tenga Drive montado y haya optado por usarlo. [Colab advierte de latencia, errores de E/S y cuotas de Drive](https://research.google.com/colaboratory/faq.html?hl=en). Evitar montar Drive automáticamente, subir pesos desde el escritorio, instalar espejos de pago o redistribuir modelos con licencias distintas.
- **Libertad de elección.** La estrategia solo depende de bytes y capacidad del transporte. Debe servir para rutas externas, cuantizaciones, GGUF divididos, CPU y proyectores. Conservar el repositorio, revisión y SHA-256 elegidos, sin cambiar a un modelo más pequeño ni omitir visión para obtener un tiempo mejor.

## Próxima comparación

La siguiente medición requiere autorización nueva. Alternar el orden, repetir en máquinas equivalentes y comparar tres y seis trabajadores para separar el beneficio de solapar archivos del de aumentar la concurrencia. Registrar por archivo bytes, reintentos, origen, transferencia y verificación, además del pico de RAM. Separar una repetición con caché de la primera descarga. La red de CPU puede diferir de la de una T4.

Para decidir la adopción, repetir en máquinas nuevas equivalentes con el mismo motor, medir desde encender hasta listo y hasta el primer texto, comprobar visión y verificar apagado. Exigir una reducción repetida del tiempo total sin más fallos, cambios de modelo ni pérdida de integridad. Registrar por separado las copias de Drive. No renovar plazos ni dejar una GPU activa para conservar su caché.
