# Arranque con llama.cpp precompilado

## Qué sabemos

La [versión b13801](https://github.com/ggml-org/llama.cpp/releases/tag/b13801) ya se distribuye compilada para Linux x86-64. La [receta oficial](https://github.com/ggml-org/llama.cpp/blob/b13801/.github/workflows/release.yml) usa CUDA 12.8.2 y deja las arquitecturas a cargo de [CMake en ggml](https://github.com/ggml-org/llama.cpp/blob/b13801/ggml/src/ggml-cuda/CMakeLists.txt). En una máquina nueva Luntria solapa dos tareas.

- Prepara los pesos GGUF y el proyector elegido, con revisión y SHA-256 por archivo.
- Instala el servidor y las bibliotecas necesarias. La descarga oficial para GPU ocupa 244.809.010 bytes de llama.cpp y 594.379.598 de CUDA. El paquete independiente para CPU ocupa 24.875.564 bytes.

El controlador [prefiere código nativo compatible y puede compilar PTX al primer uso](https://docs.nvidia.com/cuda/turing-compatibility-guide/index.html). Conserva parte del resultado en la caché CUDA. En la salida de `cuobjdump --dump-ptx --gpu-architecture sm_75` contamos 7.177 declaraciones `.entry`, incluidas familias de multiplicación de matrices, atención, cuantización y RoPE. Cuáles se ejecutan depende del modelo, el lote y la GPU. Una prueba de visión puede tocar rutas nuevas. Las mediciones históricas no identifican los kernels ejecutados ni aíslan la compilación.

Tras verificar el SHA-256 de la [descarga oficial](https://github.com/ggml-org/llama.cpp/releases/expanded_assets/b13801), inspeccionamos `libggml-cuda.so` con `cuobjdump --list-elf` y `--list-ptx`. Hay 174 entradas por arquitectura en cada grupo. Los binarios nativos cubren 86, 89 y 120a. El PTX cubre 50, 61, 70, 75, 80 y 90. Las entradas son módulos, no una cuenta de kernels ejecutados.

| Equipo | Capacidad | Código oficial específico | Decisión |
| --- | --- | --- | --- |
| Tesla T4 | 7.5 | PTX | Primera candidata para `75-real` |
| A100 | 8.0 | PTX | Siguiente candidata para `80-real` si las mediciones lo justifican |
| L4 | 8.9 | Nativo | Conservar el oficial. Comparar tamaño antes de mantener otro paquete |
| G4 con RTX PRO 6000 Blackwell | 12.0 | Nativo específico `120a` | Confirmar dispositivo y controlador en Colab. No elegir por el nombre G4 |

Referencias de [capacidades de NVIDIA](https://developer.nvidia.com/cuda-gpus), [familias de máquinas de Google](https://cloud.google.com/compute/docs/gpus) y [sufijos de CMake](https://cmake.org/cmake/help/latest/prop_tgt/CUDA_ARCHITECTURES.html). La documentación de Compute Engine no demuestra qué dispositivo entregará Colab.

## Resultado local para T4

El 30-12-2026 compilamos el commit `2342220a621866a309498e003a894d5083ec8909` con NVCC 12.8.93, GCC 12.2, CCCL 3.4.3 y CMake 3.31.8 en Debian 12 x86-64, en cuatro procesos y sin GPU. El paso de compilación y enlace duró 2.066 s en este equipo. Es un coste de construcción por versión. El servidor informó de la revisión esperada al pedir `--version` con el stub de desarrollo del controlador. Tras extraer el paquete final, `cuobjdump` encontró 174 módulos nativos `sm_75` y ningún PTX. El enlace incluye mtmd.

| Paquetes sin contar los pesos | Oficial | Candidato |
| --- | ---: | ---: |
| Servidor comprimido | 233,47 MiB | 32,01 MiB |
| Servidor y CUDA si hace falta descargar ambos | 800,31 MiB | 598,85 MiB |
| Servidor si hay bibliotecas idénticas en el sistema | 233,47 MiB | 32,01 MiB |

El ahorro es del 86,3 % en el servidor y del 25,2 % en la descarga conjunta cuando se necesita CUDA. Son tamaños de archivo. Una vista previa enviada en base64 lleva sobrecarga de transporte. El ahorro de tiempo de red depende también de qué operación termine última.

En una pasada local en WSL, sin compilar a la vez, se midieron las siguientes duraciones de instalación. Cada columna tiene un directorio temporal nuevo. Los archivos procedían del disco de Windows. El segundo y tercer ensayo copiaron y verificaron las bibliotecas del primero para simular su presencia en Linux.

| Segundos | Oficial y CUDA | Oficial con CUDA local | Candidato con CUDA local |
| --- | ---: | ---: | ---: |
| Copia y SHA-256 del servidor | 3,528 | 3,624 | 1,675 |
| Extracción del servidor | 1,797 | 12,446 | 3,301 |
| Copia y SHA-256 de CUDA | 9,444 | 24,191 | 21,627 |
| Extracción de CUDA | 19,439 | — | — |
| Tiempo conjunto | 28,884 | 24,267 | 21,628 |

La dispersión de la extracción del mismo archivo oficial muestra la sensibilidad a la E/S. El orden fue fijo y solo hay una muestra por caso. Aquí no se midieron descargas de internet, encendido, pesos, JIT ni inferencia. Las cifras no son una predicción del arranque real.

## Comparación en dos T4 reales

El 30-12-2026 probamos primero el servidor oficial y después el nativo en dos máquinas nuevas de Colab. Ambos usaron llama.cpp b13801, CUDA 12.8, Qwen3.5 9B UD-Q4_K_XL, proyector F16 y contexto de 16.384 tokens. En los dos casos la caché CUDA estaba fría, se descargaron las bibliotecas de CUDA y bastó un intento. El nativo funcionó sin recurrir al oficial.

| Tiempo en segundos | Oficial | Nativo T4 |
| --- | ---: | ---: |
| Encendido | 8,542 | 9,064 |
| Obtención y verificación del servidor | 11,741 | 49,751 |
| Extracción del servidor | 7,970 | 1,279 |
| Obtención y verificación de CUDA | 21,052 | 14,637 |
| Extracción de CUDA | 14,105 | 13,937 |
| Instalación conjunta del servidor y CUDA | 35,163 | 51,037 |
| Preparación del GGUF y el proyector | 107,658 | 113,354 |
| Descarga e instalación en paralelo | 107,68 | 113,38 |
| Carga del modelo con visión | 315,05 | 34,21 |
| De la carga anterior, preparación de visión | 157,70 | 2,10 |
| Calentamiento | 0,32 | 0,39 |
| **Desde encender hasta listo** | **434,051** | **161,473** |
| Desde encender hasta el primer texto | 436,294 | 164,086 |

El arranque se acortó **272,578 s (62,8 %)** en esta comparación. La mayor diferencia se observó durante la carga. Esa fase incluye más operaciones que la compilación JIT, cuyo tiempo no se midió por separado. El paquete nativo se subió desde el equipo por Jupyter y el oficial se descargó desde GitHub. La subida tardó más, aunque quedó cubierta por la preparación de los pesos. La descarga del GGUF por sí sola tardó 84,021 y 91,519 s, por encima del objetivo de 60 s para todo el arranque.

Ambos acertaron una suma y reconocieron el gato y sus ojos verdes en la misma foto. Ninguno respetó el límite de tres palabras para la suma. Se usó un proceso de línea de comandos nuevo para cada consulta. Hay una sola muestra por motor, con distinto transporte y orden fijo. Falta repetir en orden inverso, comprobar otros modelos y medir la descarga del paquete distribuido antes de generalizar el resultado.

## Elección y vuelta al motor oficial

El cliente incorpora [el registro revisado de motores](../remote/engines.json) en el programa remoto. Cada entrada asocia la capacidad CUDA con una terna de etiqueta, archivo y SHA-256. El registro vacío deja el motor oficial. No se consulta un índice mutable. Un equipo ambiguo, una plataforma desconocida o una entrada ausente conservan la ruta de referencia. La solicitud de CPU se respeta por separado.

El servidor se elige sin consultar el nombre del modelo. Se mantienen el GGUF original, todas sus partes, la cuantización, el contexto y el proyector. Si la instalación, el arranque o la preparación del candidato fallan, se intenta el oficial una vez con los mismos archivos. Se cierra el servidor anterior antes de liberar el puerto para el siguiente. Solo el oficial mantiene el último recurso existente de continuar con texto si falla el proyector. Comprobar `sees`. No se cambia la gráfica, no se acepta una carga accidental en CPU y no se renueva el plazo de apagado.

La clave de caché incluye dispositivo, controlador, capacidad, versión y huellas del motor y de CUDA. Se preserva la clave histórica del oficial. En un reintento solo se reutiliza su caché si ya está en la máquina. Se descarga del equipo únicamente la caché de la primera opción.

El runtime se prepara aparte. Si las tres bibliotecas de CUDA instaladas coinciden en tamaño y SHA-256 con las del paquete oficial, se copian y verifican en un directorio privado. Así se pueden evitar 594.379.598 bytes de red. Cualquier discrepancia conserva la descarga original. No basta con que se llamen igual. Falta medir con qué frecuencia coinciden en Colab.

## Compilar sin gráfica

Desde la raíz, con Python 3.11 o posterior y Docker para Linux x86-64, ejecutar `python dev/build_engine.py 75`. También admite `80`, `89`, `120a` y `multi`. Con poca memoria usar `--jobs 2`. La imagen de desarrollo es grande y solo se utiliza para construir. Nunca se envía a Colab.

El [constructor](../dev/build_engine.py) fija por huella el contenedor, el commit de llama.cpp, CCCL y CMake. El [paso sin red](../dev/build_engine.sh) compila solo el objetivo `llama-server`, con mtmd para visión y sin la web integrada. Mantiene todas las familias de modelos admitidas por esa revisión. Usa bibliotecas dinámicas de CUDA y no incluye pesos, proyectores, controladores ni bibliotecas redistribuibles de NVIDIA. Comprueba los módulos nativos y ejecuta `--version` con una biblioteca auxiliar de compilación. Las salidas quedan en `target/engines/75/` para T4. Revisar el registro de compilación, dependencias y SHA-256. Repetir la construcción antes de afirmar reproducibilidad byte a byte.

[Ollama](https://github.com/ollama/ollama/blob/main/llama/server/CMakePresets.json) cubre varias arquitecturas reales por familia de CUDA. [llama-cpp-python](https://github.com/abetlen/llama-cpp-python/blob/main/.github/workflows/build-wheels-cuda.yaml) mantiene una matriz de ruedas CUDA. En Luntria basta un servidor y su contrato HTTP local. Una variante múltiple reduce el número de paquetes, pero cada usuario descarga código de otras GPU. Construir las cuatro por separado multiplica el mantenimiento. Por eso se empieza con T4 y se mantiene el respaldo general.

## Probar antes de distribuir

1. En Linux se puede medir la instalación desde archivos locales con `python3 dev/bench_engine.py oficial.tar.gz runtime.tar.gz`. Añadir `--native candidato.tar.gz --sha256 HUELLA` para incluir el candidato. La herramienta verifica y copia cada archivo, extrae en un directorio temporal y no ejecuta el servidor. La segunda pasada simula un sistema con bibliotecas idénticas. No mide internet.
2. Para la vista previa privada, en un cliente compilado en modo de desarrollo, definir `FRAGUA_ENGINE_PREVIEW` con la ruta absoluta del archivo `.tar.gz` durante el encendido y la carga. La entrada `local` del registro fija el SHA-256 del candidato. Si se construye otro archivo, revisar y actualizar su huella y recompilar el cliente. El nombre de la ruta local nunca viaja a Colab. Se comprueba la huella en los dos extremos. El envío admite hasta 128 MiB y la espera remota se limita a 90 s. Si falta la variable, el cliente es de distribución o la verificación falla, se mantiene la ruta oficial. El transporte privado mide la subida local, no la futura distribución por Releases.
3. Para un ensayo real pedir permiso antes de encender, indicar equipo, duración máxima y unidades estimadas. Usar el mismo cliente, T4, revisión, cuantización, contexto, proyector y preguntas. Alternar A/B y B/A entre máquinas nuevas. Comparar en frío y con caché restaurada por separado. Usar perfiles aislados y documentar el origen real de la caché. Comprobar una respuesta de texto, una foto y un GGUF ajeno al catálogo con su licencia comunicada. Apagar incluso tras fallo o cancelación y verificar la baja con `fragua --json estado`.
4. Solo tras validación y autorización independiente, preparar una etiqueta de motor inmutable y un archivo con su SHA-256. Cambiar `local` por esa etiqueta en el registro y distribuir el cliente con las huellas revisadas. Para revertir, retirar la entrada. El motor se puede construir sin cambiar la aplicación ni el catálogo. Incorporar nuevas huellas de confianza requiere hoy recompilar el cliente. Un canal independiente de actualizaciones necesitaría autenticación y protección contra retrocesos.

Para verificar sin Colab, ejecutar `python remote/test_engine.py` y `python dev/test_startup.py`. La segunda prueba necesita Node y el puerto local 8790 libre. Simula el fallo de ambos motores con el plazo vencido y comprueba que el vigilante vacía la lista de máquinas del simulador. La receta de Actions emplea la imagen completa de desarrollo de NVIDIA sobre Ubuntu 24.04. La compilación local usó componentes mínimos verificados sobre Debian por la velocidad de descarga de la imagen completa. Queda pendiente ejecutar el flujo de Actions y comparar las salidas.

## Interpretar los tiempos

Medir por fuera con reloj monotónico desde antes de encender hasta `ready`, y otra vez hasta el primer texto. Conservar el JSON de `cargar` y `chat` sin preguntas ni identificadores personales. Los campos de `startup` son opcionales para mantener clientes y máquinas anteriores.

| Campo | Qué mide |
| --- | --- |
| `compile_seconds` en la construcción | Compilación y enlace fuera de Colab, excluida la descarga de herramientas |
| `startup.attempts[].seconds` | Tiempo de pared de cada instalación y nombre del paquete en `build` |
| `engine` y `runtime` en cada intento | Origen, tamaño del archivo, obtención y verificación (`fetch_seconds`), extracción (`extract_seconds`) o copia verificada del sistema (`verify_seconds`) |
| `startup.weights_seconds`, `parts[].seconds` | Preparación de los pesos y cada parte en orden. El proyector va al final cuando existe. Incluye lecturas locales, comprobación y reintentos |
| `download_seconds` | Tiempo conjunto inicial, con descargas solapadas. Un reintento tras arrancar aparece aparte en `attempts` |
| `load_seconds`, `vision_seconds`, `warm_seconds` | Carga del último motor, prueba de visión incluida en la carga y preparación de texto posterior |
| `startup.ready_seconds`, `fallback` | Tiempo total del trabajador hasta estar listo, incluidos intentos descartados, y en qué fase se cambió al oficial |
| `cuda_source`, `sees`, `first_seconds` | Origen de caché, visión operativa y espera al primer texto del chat |

No sumar tiempos solapados. Para aislar JIT en una prueba instrumentada, registrar los intervalos PTX a cubin con [CUPTI](https://docs.nvidia.com/cupti/12.9.1/api/structCUpti__ActivityJit2.html), separar aciertos de caché y unir intervalos concurrentes. Si el entorno no permite ese perfilado, declarar JIT sin medir. Restar los tiempos de dos máquinas no lo mide. Los 117,35 s históricos de descarga e instalación por sí solos superan el objetivo de un minuto.

## Coste, licencias y publicación

El [flujo manual](../.github/workflows/engine.yml) solo construye y guarda un artefacto temporal durante un día. Tiene lectura del repositorio y no publica. [GitHub no cobra el cómputo de ejecutores estándar en repositorios públicos](https://docs.github.com/en/billing/concepts/product-billing/github-actions). Los grandes y los privados tienen condiciones diferentes. Hay [límites de seis horas por trabajo y cuotas de almacenamiento](https://docs.github.com/en/actions/reference/limits). El flujo limita cada ejecución a cinco horas. Revisar espacio libre y consumo de artefactos antes de usarlo. No usar los artefactos temporales como canal de distribución.

[GitHub Releases](https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases) permite hasta 1.000 archivos por publicación, cada uno menor de 2 GiB, sin límite indicado de ancho de banda ni tamaño agregado. Preferir [publicaciones inmutables](https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases). Conservar los avisos de [llama.cpp, MIT](https://github.com/ggml-org/llama.cpp/blob/b13801/LICENSE), de los componentes incluidos y de [CCCL](https://github.com/NVIDIA/cccl/blob/v3.4.3/LICENSE). Antes de publicar revisar el paquete final y las [condiciones de NVIDIA](https://docs.nvidia.com/cuda/archive/12.8.1/eula/index.html). Los modelos conservan sus propias licencias y no se redistribuyen.
