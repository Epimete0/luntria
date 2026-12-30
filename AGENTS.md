# Guía para agentes de IA

Sirve para dos cosas: **usar** Luntria en nombre de una persona y **seguir programándola**.

## Usar Luntria

El comando conserva el nombre `fragua` por compatibilidad con Fragua. En Windows busca `fragua.exe` en la carpeta de instalación de Luntria (o Fragua en compilaciones anteriores). En Linux, el paquete `.deb` lo instala en el `PATH`. Agrega `--json` para recibir un JSON por línea; si algo falla, la salida es `{"error":{"code","detail"}}` y el código de salida es 1.

| Paso | Comando | ¿Gasta? |
| --- | --- | --- |
| Ver cómo está todo | `fragua --json estado` | No |
| Conectar la cuenta | `fragua --json entrar <cliente.json>` | No |
| Ver gráficas y modelos | `fragua --json graficas`, `fragua --json modelos` | No |
| Encender | `fragua --json encender T4 --maximo 60 --acepto-gasto` | **Sí** |
| Cargar un modelo | `fragua --json cargar qwen3.5-9b` | Sigue gastando |
| Conversar | `fragua --json chat "hola"` | Sigue gastando |
| Seguir una conversación | `fragua --json chat "hola" --nuevo`, y después `chat "…" --historial <id>` | Sigue gastando |
| Preguntar por un archivo o una foto | `fragua --json chat "¿qué dice?" --archivo nota.txt --archivo foto.jpg` | Sigue gastando |
| Leer los chats guardados | `fragua --json chats`, o `chats <id>` | No |
| Buscar otro modelo en Hugging Face | `fragua --json buscar "qwen 9b"`, y después `buscar <dueño/repositorio>` | No |
| Cargarlo | `fragua --json cargar <dueño/repositorio>`, o con la versión: `…:Q4_K_M` | Sigue gastando |
| Ver las herramientas | `fragua --json plugins` | No |
| Pasar una foto a STL | `fragua --json usar foto-a-stl foto.jpg --opcion height_mm=60 --carpeta salida` | Sigue gastando |
| Apagar | `fragua --json apagar` | Deja de gastar |

Reglas:

1. **Pide permiso antes de encender.** Di qué gráfica, cuántos minutos y el gasto aproximado. `--acepto-gasto` significa que la persona ya dijo que sí, no que tú lo decidiste.
2. **Apaga al terminar** y confírmalo con `estado`.
3. **El permiso de Google lo acepta la persona** en su navegador. No lo hagas por ella.
4. **No leas ni muestres** `~/.fragua/client.json` ni `~/.fragua/session.json`.
5. Empieza por la gráfica más barata que alcance. `modelos` indica la memoria que pide cada uno.
6. En una máquina nueva, `cargar` puede tardar 7 minutos con `qwen3.5-9b`. Espera el «listo»; no la apagues por lenta. Una línea `{"retrying": …}` es un corte pasajero: el comando sigue esperando solo. Si aun así termina con `timeout` o `network`, mira `estado` antes de concluir que falló; pedir otra vez el mismo modelo no interrumpe la carga.
7. `chat` responde sin razonar. Agrega `--razonar` solo si el problema es difícil: puede tardar minutos.
8. Un modelo que no está en la lista de Luntria tiene su propia licencia: `buscar` la muestra. Dísela a la persona antes de cargarlo.
9. `usar` saca de la gráfica al modelo del chat. `foto-a-stl` tarda 3 minutos por pieza y unos 2 y medio más la primera vez en cada máquina. Lee `report.notes`: dice qué revisar antes de imprimir.
10. Si `chat` falla con `not_stopped`, el modelo puede seguir ocupado hasta un minuto. Espera antes de mandar otro mensaje.
11. `cargar … --esperar-cache` espera hasta un minuto más para guardar en el equipo lo que compiló la gráfica. Sirve si vas a encender otra igual después; esa espera también gasta.
12. Si `chat` falla con `too_long`, el mensaje no cabe en la memoria del modelo: acórtalo o divídelo. Si termina con `"full": true`, la respuesta quedó cortada.
13. `--archivo` acepta texto, JPG y PNG. Un PDF, conviértelo antes a texto. Las fotos solo sirven con un modelo que en `modelos` traiga `eyes`; si no, responde `no_eyes` sin enviar nada. `estado` dice en `sees` si el que está cargado las ve.

### Preparar la cuenta de alguien

Solo hace falta una vez, y la persona lo hace en su navegador:

1. En [Google Cloud](https://console.cloud.google.com/), crear un proyecto y activar la **Google Colab API**.
2. En **Google Auth Platform**, configurar la app en modo **personal**.
3. En **Clientes**, crear uno de tipo **App de escritorio** y descargar el JSON.
4. Ejecutar `fragua entrar <ese archivo>` y aceptar en el navegador.

## Programar Luntria

```
crates/core      Motor. Sin interfaz ni código de una plataforma en particular
crates/cli       Comando `fragua`
crates/secrets   Cifra la llave y la sesión con la cuenta de Windows
app              App de escritorio: Tauri 2 (src-tauri) y React (src)
remote           Lo que corre en la máquina de Colab: engine.py y la lista de modelos
plugins          Tareas que no son conversar. Cómo se hacen: docs/PLUGINS.md
dev              Colab simulado, para probar sin gastar
docs/PLAN.md     Qué falta y en qué orden
```

- El código y sus comentarios van en inglés; los documentos, en español. Todo texto visible va en `app/src/i18n.ts`, en ambos idiomas.
- La lógica va en `crates/core`. La app y el comando solo la llaman.
- **Las pruebas nunca tocan el Colab real.** Usa `dev/fake-colab.mjs` ([cómo](docs/DESARROLLO.md)).
- Una máquina no puede quedar encendida por un error. Todo camino que falle después de encender debe apagarla, con una prueba que lo demuestre.
- Una comprobación que rechace una carga o apague la máquina necesita una señal **ya vista en Colab real**: el simulador acepta lo que le inventes. Anota de qué prueba salió. La 0.1.5 exigía una línea que llama.cpp no escribe en la T4.
- Un `POST` a Google sin cuerpo lleva `Content-Length: 0`; sin eso responde 411. El simulador hace lo mismo.
- En `crates/core`, pon en `Box::pin` los futuros grandes: en Windows el hilo principal tiene 1 MB de pila. Lo cuida la prueba `nothing_overflows_a_small_stack`.
- No agregues señales falsas de actividad, varias cuentas ni túneles públicos.
- Toda descarga que se ejecute lleva versión fija y huella SHA-256.
- No copies código de ColabOne: es GPL. Si copias de Colab Playground (MIT) o Daemon (Apache 2.0), conserva su aviso y anótalo en `docs/PLAN.md`.
- Antes de terminar: `cargo test --workspace`, `cargo clippy --workspace --all-targets`, `python remote/test_engine.py`, `python plugins/foto-a-stl/test_program.py` y `npm run build` en `app`.
- Mantén el registro interno de hitos solo en el equipo local. No lo publiques en el repositorio ni en las releases.
- Cuando algo quede probado o deje de funcionar, actualiza «Estado» en `docs/PLAN.md`. No marques como probado lo que solo compila.
