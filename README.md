# HWPulse

Monitor de hardware **local** para Windows 11, escrito en Rust.

Muestra en una ventana nativa (egui):

- **CPU** — uso total, por núcleo, frecuencia, marca
- **GPU NVIDIA** — uso, VRAM, temperatura, potencia, clocks, fan (vía NVML)
- **RAM / Swap**
- **Discos** — espacio usado
- **Red** — throughput por interfaz
- **Temperaturas** — GPU (NVML) + sensores que exponga el SO
- **Top procesos** por CPU o RAM
- Sparklines de los últimos ~90 s, pause, always-on-top

No envía datos a la red. Solo para uso local.

## Requisitos

- Windows 10/11
- [Rust](https://rustup.rs/) (stable)
- Toolchain C: **WinLibs MinGW** (GNU) o **VS Build Tools** (MSVC)
- Driver NVIDIA instalado (para métricas GPU; sin él el resto sigue funcionando)

La GPU se lee con NVML, que viene en el driver oficial: no hace falta Afterburner.

## Compilar y correr

```powershell
git clone https://github.com/pabloalvarez99/hwpulse
cd hwpulse
cargo build --release
.\target\release\hwpulse.exe
```

Eso necesita VS Build Tools (MSVC). Sin ellas, con **WinLibs** (GNU):

```powershell
# Una vez: WinLibs (winget) + toolchain Rust GNU
winget install --id BrechtSanders.WinLibs.POSIX.UCRT -e
rustup toolchain install stable-x86_64-pc-windows-gnu

# PATH MinGW (ajusta si winget cambió la carpeta)
$mingw = "$env:LOCALAPPDATA\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe\mingw64\bin"
$env:Path = "$mingw;$env:Path"

cargo +stable-x86_64-pc-windows-gnu build --release
.\target\release\hwpulse.exe
```

## Notas

| Métrica | Fuente | Limitación |
|--------|--------|------------|
| CPU/RAM/disco/red/procesos | `sysinfo` | Estándar Windows |
| GPU NVIDIA | NVML (`nvml-wrapper`) | Solo NVIDIA |
| Temp CPU package | Componentes del SO | Muchas boards de escritorio no exponen ACPI útil; HWPulse muestra lo que hay |
| Temp GPU | NVML | Solo la primera GPU |

Si necesitás temp de CPU package con precisión de sensor (como HWiNFO), el siguiente paso sería LibreHardwareMonitor en background o un sensor de chipset — no está en v0.1 a propósito (cero dependencias de servicios externos).

## Controles

- **Pause / Resume** — congela el muestreo
- **Always on top** — útil al jugar/debuggear
- **Per-core** — barras por núcleo lógico
- Tabs de procesos: By CPU / By RAM
