# 🖥️ Windows RDP Manager

Aplicação desktop nativa em **Rust + GPUI** para gerenciar conexões e perfis de Área de Trabalho Remota (**RDP**) no Windows, com cliente RDP embutido em Rust puro (**IronRDP**) em abas e janelas desassociadas — em um único executável, sem depender de `mstsc.exe` ou runtimes externos.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/dashboard-light.svg">
  <img alt="Tela principal do Windows RDP Manager" src="docs/screenshots/dashboard-dark.svg">
</picture>

<details>
<summary>Mais telas</summary>

![Conexões em lista](docs/screenshots/02-dashboard-list.png)
![Editor de conexão](docs/screenshots/03-connection-modal.png)
![Tela e imagem da conexão](docs/screenshots/04-connection-display.png)
![Configurações](docs/screenshots/05-settings-modal.png)

</details>

---

## 🔒 Segurança e Armazenamento de Senhas

1. **Windows DPAPI (Data Protection API)**:
   - Todas as senhas salvas em `%APPDATA%\windows-rdp-manager\connections.json` são criptografadas em repouso utilizando exclusivamente a Win32 DPAPI (`CryptProtectData` com `CRYPTPROTECT_UI_FORBIDDEN`).
   - A chave de criptografia é vinculada à sua conta de usuário do Windows e ao hardware da máquina. Para migrar senhas da versão v1 (Electron), utilize **Backup & Exportar (`.rdpbackup`)** antes de importar na versão atual.
2. **Credenciais Apenas em Memória (IronRDP)**:
   - As senhas descriptografadas são mantidas exclusivamente em memória (limpas com `zeroize` ao encerrar a sessão) e entregues diretamente ao cliente **IronRDP** (TLS / CredSSP NLA), sem gravar no Windows Credential Manager, sem exposição em linha de comando e sem gerar arquivos `.rdp` temporários.
3. **Backup e Exportação com Senha Mestra (AES-256-GCM + Argon2id)**:
   - Exportação e importação `.rdpbackup` com chave derivada por Argon2id e cifra autenticada AES-256-GCM. Backups antigos (PBKDF2-HMAC-SHA256) continuam sendo importados.
4. **Certificado do Servidor**:
   - O certificado do servidor RDP e do RD Gateway é validado pelo Windows. Se for autoassinado ou inválido, o app mostra a impressão digital e pergunta antes de enviar a senha. A escolha pode ser lembrada por servidor, com novo aviso se o certificado mudar.

Veja na [política de privacidade](PRIVACY.md) quais dados o app guarda e o que ele envia pela rede.

---

## 🚀 Funcionalidades

- 🎨 **Interface no estilo do Windows 11**: acompanha o tema claro ou escuro, a cor de destaque e o fundo Mica do sistema, inclusive quando você os troca com o app aberto. Os botões no canto inferior esquerdo fixam o tema **Claro** ou **Escuro**, ou voltam a seguir o **Sistema**. No Windows 10, usa fundo sólido.
- ⚡ **Cliente RDP Embutido em Abas (IronRDP)**:
  - Múltiplas sessões simultâneas em abas dentro do próprio aplicativo, com barra de controles (Smart Sizing, Reconectar, Tela Cheia, Desassociar e Desconectar).
  - **Janelas Desassociadas e Tela Cheia Nativa**: desassocie qualquer sessão para uma janela independente ou abra em tela cheia com barra flutuante arrastável (exibindo status, nome, `host:porta`, Minimizar e controles rápidos).
  - **Tamanho das Janelas Lembrado**: a janela principal e a janela desassociada de cada conexão reabrem com o último tamanho usado (inclusive maximizada).
  - **Modo encaixado global**: um botão na barra superior (ou em Configurações) faz toda nova conexão abrir em aba, mesmo que o perfil peça tela cheia ou janela separada.
- ⌨️ **Entrada, Cursor e Área de Transferência Nativos**:
  - Repasse de atalhos do sistema (`Win`, `Alt+Tab`, `Ctrl`, `Alt`) para a sessão remota via hook `WH_KEYBOARD_LL` quando em foco.
  - Cursor remoto nativo (`HCURSOR`) atualizado dinamicamente pelo servidor.
  - Clipboard bidirecional (texto, imagens e arquivos entre host e sessão remota) e redirecionamento de áudio.
  - **Unidades e impressoras** (desativadas por padrão, em cada conexão): compartilhe todas as unidades ou só as escolhidas, com leitura e gravação pelo computador remoto, e imprima nas impressoras deste computador. O Windows remoto só cria a impressora se tiver um driver com o mesmo nome, porque o Easy Print não é suportado, e impressoras virtuais que perguntam onde salvar, como a Microsoft Print to PDF, não geram o arquivo. Unidades e impressoras conectadas durante a sessão entram ao reconectar.
- 🔊 **Som e Microfone por Conexão**: botões na barra da sessão (aba, janela separada e tela cheia) para ativar/desativar o som, ajustar o volume e ativar/desativar o microfone sem reconectar. Em Configurações, escolha o dispositivo de saída e o microfone, ou deixe em "Dispositivo padrão" para acompanhar o que o Windows estiver usando.
- 🎯 **Verificador de Porta TCP (Ping 3389)**: teste em lote concorrente, manual (`F5`) ou periódico configurável.
- 🖥️ **Configurações de Tela e Auto-conexão**: Tela Cheia, janela/aba, resoluções personalizadas, Smart Sizing, redimensionamento dinâmico, profundidade de cor e auto-conexão ao iniciar o app.
- 📁 **Organização por Grupos, Favoritos e Tags**: categorização, busca instantânea (`Ctrl + K`), visão em grade ou em lista. Conexões fora de uso podem ficar inativas e ser reativadas com um clique.
- 🔔 **Bandeja do Sistema e Jump List**: minimização/fechamento para a bandeja, menu dinâmico de recentes e conexões, inicialização com o Windows (`--hidden`), instância única via Mutex/Named Pipe e Jump List nativa da barra de tarefas.
- 🌐 **RD Gateway e Domínio**: suporte a conexão via Remote Desktop Gateway e autenticação com domínio.

---

## 🛠️ Arquitetura e Requisitos

Aplicação 100% nativa em **Rust** (binário único):

- **Interface (GPUI)**: `src/ui/` usa `gpui-kit` (GPUI com renderização DirectX/DirectWrite) para o dashboard, barra de abas, sessões embutidas e janelas desassociadas.
- **Cliente RDP (IronRDP)**: `src/services/ironrdp_session.rs` integra `ironrdp-client` (`rustls`, `cliprdr-native`, áudio, `rdpdr`, `gateway`) e `ironrdp-rdpdr-native` (unidades e impressoras) sobre runtime assíncrono `tokio`, com thread STA/OLE dedicada para clipboard nativo do Windows. O backend de áudio é uma cópia adaptada em `vendor/ironrdp-rdpsnd-native` (veja o README da pasta).
- **Integração Win32/COM**: `src/platform/` e `src/services/crypto.rs` usam a crate `windows` (DPAPI, `WH_KEYBOARD_LL`, `HCURSOR`, Jump List, Named Pipe/Mutex), `tray-icon` e `rfd`.

### Requisitos de Build
- Windows 10 ou Windows 11 (x64)
- Toolchain Rust MSVC (`rustc` + Visual Studio Build Tools / C++ MSVC)

### Comandos

```powershell
# Executar em modo desenvolvimento (usa dados próprios em %APPDATA%\windows-rdp-manager-dev
# e roda em paralelo ao aplicativo instalado, sem acessar as conexões dele)
cargo run

# Rodar testes automatizados
cargo test

# Verificar lints
cargo clippy --all-targets -- -D warnings

# Gerar binário otimizado em target/release/
cargo build --release
```

O executável único gerado fica em:
- `target/release/windows-rdp-manager.exe`

As releases publicadas no GitHub Actions incluem o instalador/atualizador one-click (`-setup.exe`, Inno Setup em `build/installer.iss`, que atualiza versões instaladas no sistema e migra instalações antigas da v1) e o executável portátil único (`.exe`, sem necessidade de instalação ou extração).

### Imagens e ícone

```powershell
# Recria docs/screenshots/dashboard-dark.svg e dashboard-light.svg (requer PowerShell 7)
pwsh scripts/generate-readme-svg.ps1

# Captura uma tela do app real em target/screenshots/ (-Screen e -Theme escolhem qual)
pwsh scripts/generate-screenshots.ps1 -Screen settings -Theme light

# Recria os PNG e ICO do aplicativo a partir de assets/icon.svg
pwsh scripts/generate-icon.ps1
```

Os SVG são desenhados pelo script, não capturados: se a interface mudar, compare com a captura e ajuste as medidas nele. A captura abre o app com as conexões fictícias de `examples/screenshot.rs` em uma pasta temporária. Nenhum deles usa os dados ou a instância do aplicativo instalado.

---

## 🧪 Servidor RDP de Teste (RDPTest)

Para testar o cliente embutido contra uma conexão RDP real sem precisar de um Windows Server, o projeto inclui a pasta [`RDPTest/`](RDPTest/Dockerfile) com o Dockerfile de um servidor **xrdp** mínimo (Alpine + Openbox + xterm). A senha de teste é passada ao subir o contêiner (não fica gravada na imagem).

**Com `wslc` (nativo do WSL — ou substitua `wslc` por `docker`):**

```powershell
# Constrói a imagem
wslc build -t rdp-test:latest RDPTest

# Sobe o servidor em 127.0.0.1:13389
wslc run -d --name rdp-test -p 127.0.0.1:13389:3389 -e RDP_USER=tester -e RDP_PASSWORD=<senha-de-teste> rdp-test:latest

# Parar / iniciar novamente / verificar
wslc stop rdp-test
wslc start rdp-test
wslc list
```

No app, crie uma conexão com host `127.0.0.1`, porta `13389`, usuário `tester` e a senha definida acima.

Observação: o xrdp utiliza TLS com certificado autoassinado (sem NLA). Na primeira conexão, o app pergunta se você confia nele.

---

## ⌨️ Atalhos de Teclado

- `Ctrl + K`: Focar campo de busca
- `Ctrl + N`: Abrir formulário de nova conexão
- `F5`: Atualizar status de conectividade (ping em lote)
- `Esc`: Fechar modal aberto
- `Duplo Clique`: Conectar imediatamente ao servidor

---

## ⚠️ Problemas Conhecidos

### Erro ao salvar backup em Documentos / Imagens / Área de Trabalho (Acesso Controlado a Pastas)

Se o **Acesso Controlado a Pastas** (proteção contra ransomware do Windows Defender) estiver ativo, o Windows bloqueia apps não permitidos de gravar nas pastas protegidas — `Documentos`, `Imagens`, `Área de Trabalho` etc., **inclusive quando estão redirecionadas para o OneDrive**. Nesse caso o Windows devolve um erro enganoso, como *"Arquivo não encontrado"* / *"O sistema não pode encontrar o arquivo especificado"* (os error 2), em vez de "acesso negado".

O app detecta essa situação ao exportar um backup e mostra o aviso **"Gravação bloqueada pelo Windows Defender"** com um botão para abrir a tela de proteção contra ransomware. O bloqueio também aparece no Visualizador de Eventos em `Microsoft-Windows-Windows Defender/Operational` (Event ID `1123`).

O app não contorna essa proteção (ela é uma barreira de segurança). Para resolver, escolha uma das opções:

1. **Pela interface:** Segurança do Windows → Proteção contra vírus e ameaças → Gerenciar proteção contra ransomware → **Permitir um app por meio de Acesso a pastas controladas** → **Adicionar um aplicativo permitido** → *Aplicativos bloqueados recentemente* (o `Windows RDP Manager.exe` aparece lá).
2. **Pelo PowerShell (como Administrador):**

   ```powershell
   Add-MpPreference -ControlledFolderAccessAllowedApplications "$env:LOCALAPPDATA\Programs\windows-rdp-manager\Windows RDP Manager.exe"
   ```

3. **Ou** salve o backup em uma pasta não protegida (por exemplo, `Downloads` ou outra unidade).

## Licença

Distribuído sob a licença [MIT](LICENSE.md).
