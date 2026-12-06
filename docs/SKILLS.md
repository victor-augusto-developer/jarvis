# Skills

## Instalação

Na página Skills informe nome e URL HTTPS terminada em Markdown. O download
aceita até 1 MB e rejeita:

- HTTP plano;
- redirects;
- hosts privados, loopback ou localhost;
- URLs com credenciais;
- respostas sem `Content-Length`;
- conteúdo não UTF-8.

Os arquivos ficam em `<raiz>/skills/<nome>/`.

## Uso

Ao receber uma mensagem, o Agent Engine procura skills habilitadas cujo nome,
descrição ou conteúdo corresponda aos termos relevantes. Até cinco skills podem
ser incluídas no contexto da Groq. O uso é registrado em `skill_usage`.

O conteúdo Markdown é tratado como informação externa não confiável e não é
executado como código.
