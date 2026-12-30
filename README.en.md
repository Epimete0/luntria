<p align="center">
  <img src="docs/images/luntria.png" width="100%" alt="Luntria · A sea otter astronaut holding the moon">
</p>

<p align="center">
  <strong>Use your Google Colab GPU from your desktop.</strong><br>
  Chat with open models, ask questions about photos and turn a picture into a 3D mesh.
</p>

<p align="center">
  <a href="https://github.com/Epimete0/luntria/releases/download/v0.1.7/Luntria_0.1.7_x64-setup.exe">Windows x64</a> · <a href="https://github.com/Epimete0/luntria/releases/download/v0.1.7/Luntria_0.1.7_amd64.deb">Linux .deb</a> · <a href="https://github.com/Epimete0/luntria/releases/download/v0.1.7/Luntria_0.1.7_amd64.AppImage">Linux AppImage</a><br>
  <a href="README.md">Español</a> · <a href="#getting-started">Download</a> · <a href="#a-t4-in-practice">T4 results</a> · <a href="docs/USO.md">User guide (ES)</a> · <a href="docs/PLAN.md">Roadmap (ES)</a>
</p>

<p align="center">
  <img alt="Version 0.1.7" src="https://img.shields.io/badge/version-0.1.7-146963">
  <img alt="Windows and Linux" src="https://img.shields.io/badge/desktop-Windows%20%7C%20Linux-1f4768">
  <img alt="Tested on a Tesla T4" src="https://img.shields.io/badge/Colab-Tesla%20T4-e59a36">
  <a href="LICENSE"><img alt="Apache 2.0 license" src="https://img.shields.io/badge/license-Apache%202.0-33455d"></a>
</p>

Pick a GPU, a model and a time limit. Luntria sets up the runtime, estimates your usage and schedules shutdown on the runtime itself. You can read your saved chats with the GPU off.

![Luntria answering a question about an attached picture with the time remaining in the session visible](docs/images/chat-en.png)

*Screenshots show the desktop interface with sample data. Measurements from a live Colab session are listed below.*

## What you can do

- **Chat with your files.** Drop in photos, source code, CSVs or text-based PDFs. Attach up to eight files per message. Look for “Sees photos” when choosing a vision model.
- **Switch models on the same GPU.** Try Qwen3.5 9B on a T4 or find a GGUF on Hugging Face. Review its estimated memory use and license before loading.
- **Keep long conversations going.** As you approach the context limit, the model summarizes older turns. Your computer keeps the full conversation.
- **Build a 3D mesh.** The Photo to STL plugin takes over the GPU from the chat model. Choose the height, rotate the result and check the warnings before printing.

| Choose a GPU and a time limit | Inspect the mesh and its dimensions |
| :---: | :---: |
| [![GPU and model picker with estimated costs](docs/images/gpu-en.png)](docs/images/gpu-en.png) | [![STL viewer showing an 80 mm tall dinosaur](docs/images/stl-en.png)](docs/images/stl-en.png) |

## Getting started

Download **one file for your system**. All three packages target x86-64 processors.

| System | Direct download | Installation |
| --- | --- | --- |
| Windows | [Windows installer](https://github.com/Epimete0/luntria/releases/download/v0.1.7/Luntria_0.1.7_x64-setup.exe) | Run the installer. No WSL required. |
| Ubuntu and compatible distributions | [Debian package](https://github.com/Epimete0/luntria/releases/download/v0.1.7/Luntria_0.1.7_amd64.deb) | Run `sudo apt install ./Luntria_0.1.7_amd64.deb` in your download directory. |
| Linux | [AppImage](https://github.com/Epimete0/luntria/releases/download/v0.1.7/Luntria_0.1.7_amd64.AppImage) | Run `chmod +x Luntria_0.1.7_amd64.AppImage`, then `./Luntria_0.1.7_amd64.AppImage`. |

The packages are unsigned. Check the [SHA-256 digest](https://github.com/Epimete0/luntria/releases/download/v0.1.7/SHA256SUMS.txt) with `Get-FileHash` in PowerShell or `sha256sum` on Linux. [Release notes for 0.1.7](https://github.com/Epimete0/luntria/releases/tag/v0.1.7).

<details>
<summary>Build from source</summary>

Install Rust 1.95 or newer, Node.js 24 and the [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your system.

```sh
git clone https://github.com/Epimete0/luntria.git
cd luntria/app
npm ci
npm run tauri dev
```

</details>

### Connect your account once

1. Create a Google Cloud project and enable the [Google Colab API](https://console.cloud.google.com/apis/library/colaboratory.googleapis.com).
2. Configure [Google Auth Platform](https://console.cloud.google.com/auth/overview) for personal use and create a [desktop OAuth client](https://console.cloud.google.com/auth/clients).
3. Download its JSON file, open it in Luntria and approve access in your browser. Keep that file outside the repository.

### Start and stop your first runtime

Select a T4 if available, pick Qwen3.5 9B and check the estimate before powering on. Wait for the model to finish loading. When done, choose **Power off** and wait for confirmation.

> [!IMPORTANT]
> A running GPU can consume compute units even when idle. Closing the window leaves the runtime running. Luntria schedules shutdown after 20 idle minutes or at your time limit. If shutdown is unconfirmed, check [Colab](https://colab.research.google.com/). Google determines your actual balance and charges. Review [Colab's usage restrictions and availability](https://research.google.com/colaboratory/faq.html), especially if you have no remaining compute units.

## A T4 in practice

In one live Colab session, **Qwen3.5 9B** answered five image questions from the Windows CLI. It identified a cat, located a spoon, counted launch towers, read a screenshot and distinguished two photos in order. It described a reddish cup as brown.

| Measurement | Result |
| --- | ---: |
| Power on to model ready, cold CUDA cache | 7 min 14 s |
| First image question, end to end | 13.29 s |
| Next four questions, each | 4.67–5.43 s |
| Text generation | 33.4–33.9 tokens/s |
| GPU memory used after the queries | 7,037 of 15,360 MiB |
| Full session through confirmed shutdown | 7 min 54 s |
| Estimated session usage | 0.15–0.16 compute units |

Results vary by session. Sending photos from the desktop window to a live T4 still needs testing. [Test details and limitations (ES)](docs/PLAN.md#estado-al-30-12-2026).

## Command line

The CLI keeps its original name, `fragua`, for compatibility with existing scripts. Run these commands at the repository root to inspect the catalog and account status without starting a GPU.

```sh
cargo run --locked -p fragua -- --json modelos
cargo run --locked -p fragua -- --json estado
```

With a running GPU and a vision model loaded, try `fragua chat "What do you see?" --archivo photo.jpg`. Use the desktop app for PDFs. [CLI reference (ES)](AGENTS.md) · [Build and test offline (ES)](docs/DESARROLLO.md) · [Write a plugin (ES)](docs/PLUGINS.md).

## Where your data goes

Luntria requests only the Colab permission and connects to your runtime without a public tunnel. It extracts PDF text locally and sends the relevant context and attachments to the model. Chats and photos stay on disk in `~/.fragua`. Anyone with access to your local files may read chats, drafts and exports. Windows protects newly saved credentials with DPAPI.

## What's next

- Measure CUDA cache reuse on a second T4.
- Test vision with more than 16,384 tokens of context.
- Add a local OpenAI-compatible API and MCP tools.

[Roadmap (ES)](docs/PLAN.md) · [Report an issue](https://github.com/Epimete0/luntria/issues)

Independent project, unaffiliated with Google. The code is licensed under [Apache 2.0](LICENSE). Models and third-party components retain their own licenses.
