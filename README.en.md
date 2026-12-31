<p align="center">
  <img src="docs/images/luntria.png" width="680" alt="Luntria · An astronaut otter holding the moon">
</p>

<p align="center">
  <strong>Run AI models from your desktop with the GPU in your Google Colab account.</strong><br>
  Ask questions about files, analyze images or turn a photo into a 3D mesh.
</p>

<p align="center">
  <strong>Stable release 0.1.7</strong> · <a href="https://github.com/Epimete0/luntria/releases/download/v0.1.7/Luntria_0.1.7_x64-setup.exe">Windows x64</a> · <a href="https://github.com/Epimete0/luntria/releases/download/v0.1.7/Luntria_0.1.7_amd64.deb">Linux .deb</a> · <a href="https://github.com/Epimete0/luntria/releases/download/v0.1.7/Luntria_0.1.7_amd64.AppImage">Linux AppImage</a><br>
  <a href="README.md">Español</a> · <a href="#what-you-can-do">Examples</a> · <a href="#how-luntria-is-changing">What's new</a> · <a href="#getting-started">Installation</a> · <a href="docs/USO.md">User guide (ES)</a>
</p>

**Luntria is an [open-source](LICENSE) desktop app for Windows and Linux.** You can work with a model that won't fit on your PC. Colab downloads and runs the model. From your desktop, you choose the GPU, check the usage estimate and decide when to shut it down. Your conversations remain available after shutdown.

**Preview of the new interface** · These screenshots show the development build with sample data. The [stable 0.1.7 release](https://github.com/Epimete0/luntria/releases/tag/v0.1.7) still uses [this layout](docs/images/chat-en.png).

[![Qwen3.5 9B describes Orbi and suggests alt text. The T4, time remaining and power-off button appear above the chat.](docs/images/preview-chat-en.png)](docs/images/preview-chat-en.png)

## What you can do

| If you have… | Try this in Luntria |
| --- | --- |
| A text-based PDF report | Drop it into the chat and ask “Which decisions were made and what still needs to be done?” |
| A screenshot | Pick a model marked **Sees photos** and ask “What does this error mean and what should I check first?” |
| Source code and a sample file | Attach both and ask “Why does the first row of my CSV disappear? Suggest a test for this.” |
| A photo of an object | Open **Photo to STL**, set the height and generate a mesh. Rotate it, check the dimensions and review the warnings before printing. |

Attach up to eight files per message. Pick a model from the catalog or search for a **compatible GGUF on Hugging Face**. Check its license and memory requirements. You can switch models on the same GPU if it has enough memory. Photo to STL takes over the GPU from the chat model while it runs.

| Draft a message before powering on | Inspect the mesh before printing |
| :---: | :---: |
| [![Home screen with Qwen3.5 9B, a T4, a one-hour limit and estimated usage](docs/images/preview-gpu-en.png)](docs/images/preview-gpu-en.png) | [![Dark mode 3D viewer showing an 80 mm tall dinosaur and its volume](docs/images/preview-stl-en.png)](docs/images/preview-stl-en.png) |

## How Luntria is changing

**Available in 0.1.7.** Ask questions about documents and photos, search chats, export them as JSON and read them with Colab off. When a conversation approaches the model's context limit, Luntria summarizes older messages and keeps the full history on your computer.

**In development.** The new home screen brings your draft, model, GPU and time limit together. Select the model name to compare speed, balance and power profiles. You can review usage from the sidebar and switch between light and dark themes.

<details>
<summary>Preview the new Colab setup and model picker</summary>

| Connect your account before starting a runtime | Compare models, memory and licenses |
| :---: | :---: |
| [![Two-step Google Colab setup with a desktop client](docs/images/preview-connect-en.png)](docs/images/preview-connect-en.png) | [![Model profiles, vision support and Hugging Face search](docs/images/preview-models-en.png)](docs/images/preview-models-en.png) |

</details>

### How long startup takes

We measured two experimental improvements with **Qwen3.5 9B and vision**. The 0.1.7 installers still use the standard engine and download method.

| Live Colab test | Standard | Experimental | Reduction |
| --- | ---: | ---: | ---: |
| [T4 from power-on to chat ready](https://github.com/Epimete0/luntria/blob/dca2f06e664b8b182cb8a7cf88f4bb850723eaf6/docs/MOTOR.md#comparación-en-dos-t4-reales), cold CUDA cache | 7 min 14 s | 2 min 41 s | **62.8%** |
| [CPU download and verification of the model and vision projector](https://github.com/Epimete0/luntria/blob/dca2f06e664b8b182cb8a7cf88f4bb850723eaf6/docs/DESCARGAS.md#comparación-con-archivos-completos-en-cpu-de-colab) | 87.67 s | 71.92 s | **18.0%** |

The precompiled engine reduced load time on the T4. On CPU, downloading the model and vision projector together cut the wait. These were separate tests with one run per method. The savings cannot be added together. Startup in under a minute remains a goal.

[0.1.7 vision test on a T4](#a-t4-in-practice) · [Experimental code](https://github.com/Epimete0/luntria/tree/dev/arranque-optimizado) · [Roadmap (ES)](docs/PLAN.md)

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

In a live Colab session with version 0.1.7, **Qwen3.5 9B** answered five image questions from the Windows CLI. It identified a cat, located a spoon, counted launch towers, read a screenshot and distinguished two photos in order. It described a reddish cup as brown.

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

- Repeat the startup and download tests with more models and GPUs.
- Test vision with more than 16,384 tokens of context.
- Add a local OpenAI-compatible API and MCP tools.

[Roadmap (ES)](docs/PLAN.md) · [Report an issue](https://github.com/Epimete0/luntria/issues)

Independent project, unaffiliated with Google. The code is licensed under [Apache 2.0](LICENSE). Models and third-party components retain their own licenses.
