# Plugins

Un plugin usa la gráfica para algo distinto de conversar. Recibe **un archivo y unas opciones**, y deja **un archivo**. Su programa corre solo en la máquina de Colab, nunca en el equipo de la persona.

Mientras trabaja, ocupa el lugar del modelo de chat: los dos quieren la gráfica entera.

## El primero: `foto-a-stl`

Convierte la foto de un objeto en una pieza cerrada, a escala y apoyada en la cama.

1. Endereza la foto y recorta el objeto con BiRefNet. Si la foto ya viene recortada, usa ese recorte.
2. TripoSG imagina la forma completa, incluida la parte que no se ve.
3. Quita migajas y huecos internos y asienta la pieza sobre su cara más plana, porque una foto desde arriba la deja inclinada. La lleva al alto pedido y corta lo mínimo de la base para que quede plana.
4. Escribe el STL, lo vuelve a leer y comprueba que está cerrado. Si no lo está, no lo entrega.
5. Avisa si hay partes sueltas, zonas de menos de 0,8 mm o muy poco apoyo.

En una T4 tarda 3 minutos por pieza, y unos 2 minutos y medio más la primera vez en cada máquina, porque descarga 8 GB.

Resulta mejor con **un solo objeto, entero y bien iluminado**. La parte de atrás la inventa. No sirve para medidas exactas, como un repuesto.

TripoSG, BiRefNet y sus bibliotecas tienen licencia MIT o Apache 2.0. Dentro del repositorio de TripoSG hay una carpeta, `flashvdm`, con una licencia de Tencent que no vale en Europa: el plugin no la descarga ni la usa. Tampoco usa RMBG-1.4, que prohíbe el uso comercial.

## Cómo hacer uno

Crea una carpeta en `plugins/` con dos archivos y agrega su nombre a `ALL`, en `crates/core/src/plugins.rs`. La app y el comando lo muestran sin más cambios. Si el resultado no es un STL, la app todavía no sabe dibujarlo.

### `plugin.json`

| Campo | Qué es |
| --- | --- |
| `id`, `version` | Letras minúsculas, números y guiones. Cambia `version` si cambian los paquetes o los archivos |
| `memory` | Memoria mínima de la gráfica, en GB |
| `minutes` | Tiempo máximo de trabajo. Si se pasa, se corta |
| `accept` | Terminaciones de los archivos que recibe |
| `result` | Nombre del archivo que deja en `out/` |
| `options` | Números con `min`, `max` y `default`, o un sí o no |
| `es`, `en` | Nombre, descripción y los textos de `steps`, `errors` y `notes` |
| `packages` | Paquetes de Python con versión y huellas SHA-256. Quedan en una carpeta propia |
| `files` | Archivos que descarga: dirección con versión fija, tamaño y huella SHA-256 |

### `program.py`

Corre dentro de la carpeta de su trabajo, con el Python de Colab, que ya trae PyTorch:

- `job.json` trae `input` (el nombre del archivo en `in/`) y `options`.
- La variable `FRAGUA_PLUGIN` apunta a la carpeta donde quedaron sus archivos.
- Cuenta cómo va imprimiendo `@@step {"step": "shape", "progress": 0.4}`.
- Si algo falla y la persona puede resolverlo, imprime `@@step {"error": "no_object"}` y termina con código 1.
- Deja el resultado en `out/`. También puede dejar `out/report.json`; sus `notes` son claves de los textos del manifiesto.

## Probar sin gráfica

```sh
pip install manifold3d==4.0.0 trimesh==5.2.6 numpy scipy scikit-image pillow
python plugins/foto-a-stl/test_program.py
```

Eso prueba el recorte y la pieza con formas inventadas. Usa esas versiones: con `manifold3d` 3.5.4 falla la prueba de la superficie abierta. Si no quieres cambiar las de tu equipo, instálalas en un entorno aparte.

`python plugins/foto-a-stl/test_shape.py` comprueba que TripoSG siga funcionando con las bibliotecas de Colab, que cambian seguido. Usa modelos diminutos y no pide gráfica; el propio archivo dice qué instalar. Córrelo **antes** de encender una máquina para arreglar el plugin: tres de las cuatro fallas que tuvo se ven ahí.

La forma de verdad solo se ve en una gráfica.
