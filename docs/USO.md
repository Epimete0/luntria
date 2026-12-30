# Guía de uso de Luntria

[Instalación y conexión](../README.md#primeros-pasos) · [Comandos](../AGENTS.md) · [Plugins](PLUGINS.md)

Luntria se llamaba Fragua. El comando sigue siendo `fragua` y la carpeta local sigue siendo `~/.fragua`. No necesitas mover tus conversaciones.

## Control del tiempo y del gasto

Elige una gráfica y un límite antes de encender. Mientras la máquina siga activa puede gastar unidades. Al terminar pulsa **Apagar** y confirma la baja. Si pierdes la conexión, comprueba las sesiones en [Colab](https://colab.research.google.com/).

En **Consumo y rendimiento** puedes consultar el último registro de cada sesión observada en la ventana. El importe se calcula con la tarifa alta estimada. El saldo y los cargos reales se consultan en Colab. Si aparece «Estado sin confirmar», vuelve a consultar antes de cerrar. Espera la confirmación del apagado. En Foto a STL puedes marcar **Apagar esta máquina al guardar la pieza** antes de empezar.

Los perfiles de modelo permiten comparar tamaño y contexto. En una T4 se recomienda Qwen3.5 9B para uso general. Si buscas comprobar la conexión con una descarga pequeña, el modelo de prueba pesa unos 0,6 GB. Elegir el perfil rápido mantiene la gráfica seleccionada y su tarifa.

Puedes buscar chats por título, renombrarlos y exportarlos en JSON a Descargas. Los borradores y los registros de consumo y de piezas se guardan en el perfil local de la ventana. Los chats y sus resúmenes se guardan en la carpeta local de Luntria. Al escribir una pregunta se envía el contexto necesario al modelo de tu máquina. Ten en cuenta que los chats, borradores y exportaciones son legibles para quien tenga acceso a esos archivos del perfil.

En Windows, cada credencial que se escribe a partir de la versión 0.1.5 se protege con DPAPI del usuario actual. Las anteriores siguen siendo legibles y se actualizan cuando se vuelven a guardar. Las versiones anteriores no pueden abrir las nuevas credenciales protegidas.

Con un chat abierto, «Cambiar modelo» permite elegir otro que quepa en la misma gráfica. La máquina sigue gastando mientras cambias de modelo. Para dejar de gastar, pulsa «Apagar». Puedes abrir los chats guardados incluso sin iniciar sesión.

## Archivos y fotos

Pulsa «Adjuntar», arrastra los archivos a la ventana o pégalos. Caben 8 por mensaje.

- **PDF:** se saca el texto en tu equipo. Si está escaneado no tiene texto: adjunta fotos de sus páginas. Los dibujos de un PDF no se leen.
- **Texto y código:** cualquier archivo de texto, también los CSV de Excel. Un Word o un Excel hay que guardarlo antes como PDF.
- **Fotos:** solo con un modelo que diga «Ve fotos». Se achican antes de enviarlas, y se guardan en `~/.fragua/photos` mientras exista el chat que las muestra.

Todo cuenta para la memoria del modelo. Con 16.384 tokens caben unas 15 páginas de texto; una foto ocupa como una más.

En el comando: `fragua chat "¿qué dice?" --archivo foto.jpg`. Acepta texto, JPG y PNG, no PDF.

## Carga y respuesta

Al abrir un chat vacío verás cuánto duraron la descarga e instalación, la carga y la preparación del modelo. Al terminar cada respuesta verás cuánto tardó en llegar el primer texto y cuántos tokens generó por segundo.

Luntria conserva los modelos descargados en la máquina mientras existe y hay espacio. Si la gráfica produce una caché compatible, la app intenta guardar en `~/.fragua/cuda` una copia de las instrucciones compiladas para otra máquina con la misma gráfica, controlador y motor. Esa copia no incluye el modelo ni las conversaciones.

En el comando, `fragua cargar qwen3.5-9b --esperar-cache` permite esperar la copia de CUDA tras la carga. No amplía el límite y la máquina sigue gastando durante esa espera. La ventana la guarda en segundo plano. Puedes borrarla desde **Consumo y rendimiento** cuando no haya una máquina seleccionada.

`fragua chat "hola"` mantiene la pregunta aislada. Con `fragua chat "hola" --nuevo` se crea un chat local y se devuelve su identificador. Usa `fragua chats` para listar los chats, `fragua chats ID` para leer uno y `fragua chat "continúa" --historial ID` para seguirlo. Conversar requiere una máquina con el modelo cargado. Leer chats es local.

Para conservar también el modelo entre máquinas, puedes marcar la opción de Drive en cada carga o usar `fragua cargar prueba --drive`. Requiere que Drive ya esté montado en `/content/drive/MyDrive` **en la máquina de Colab**. Luntria no conecta Drive ni pide permisos adicionales. Guarda los archivos en `Fragua/modelos` con su huella SHA-256 como nombre. Pueden ocupar varios GB. Si Drive falta o falla la verificación, sigue con la descarga normal. Apagar o cambiar de modelo mientras se guarda la copia puede interrumpirla.
