# Voz

## Linux

Instale Python, PortAudio, Vosk e SoundDevice:

```bash
sudo apt install python3 python3-pip portaudio19-dev
python3 -m pip install --user vosk sounddevice
```

Configure um modelo Vosk Português em:

- `VOSK_MODEL_PATH`;
- `~/.local/share/tipo-jarvis/vosk-model`;
- `/opt/tipo-jarvis/vosk-model`.

O engine usa PipeWire/PulseAudio/ALSA por `wpctl`, `pactl` ou `arecord`.
TTS usa `spd-say`, `espeak-ng` ou `espeak`.

## Windows

STT usa `System.Speech` no PowerShell. TTS usa
`System.Speech.Synthesis`. Vosk/SoundDevice não são necessários para o engine
Windows.

## Configuração

Ative palavra de ativação e, opcionalmente, escuta em segundo plano nas
Configurações. Se a palavra "Jarvis" for detectada sem comando, o timeout
configurado pode solicitar "Olá, senhor. Qual é o problema?" uma vez.

Microfone desconectado, suspensão, retomada e troca de dispositivo dependem de
teste com o hardware real.
