# 🖥️ Windows RDP Manager

Aplicação desktop nativa em **Rust + GPUI** para gerenciar conexões e perfis de Área de Trabalho Remota (**RDP**) no Windows, com cliente RDP embutido (`RdpHost.exe` / ActiveX `mstscax.dll`) e integração nativa ao **`mstsc.exe`**.

![Dashboard Principal - Windows RDP Manager](docs/screenshots/01-dashboard-grid.png)

---

## 🔒 Segurança e Armazenamento de Senhas

1. **Windows DPAPI (Data Protection API)**:
   - Todas as senhas salvas em `%APPDATA%\windows-rdp-manager\connections.json` são criptografadas em repouso utilizando exclusivamente a Win32 DPAPI (`CryptProtectData` com `CRYPTPROTECT_UI_FORBIDDEN`).
   - A chave de criptografia é vinculada à sua conta de usuário do Windows e ao hardware da máquina. Para migrar senhas da versão v1 (Electron), utilize **Backup & Exportar (`.rdpbackup`)** antes de importar na versão atual.
2. **Cliente Embutido em Memória & Credential Manager (`CredWriteW`)**:
   - No modo **Cliente Embutido** (padrão), a senha é entregue ao controle ActiveX (`mstscax.dll`) em memória via stdin JSON sem passar pelo Credential Manager nem pela linha de comando.
   - Nos modos `mstsc.exe /v` e `.rdp`, a credencial temporária (`TERMSRV/<host>`) é gravada com persistência de sessão (`CRED_PERSIST_SESSION`) via `CredWriteW` nativo em Rust e removida automaticamente (`CredDeleteW`) quando a última sessão é encerrada.
3. **Backup e Exportação com Senha Mestra (AES-256-GCM + PBKDF2)**:
   - Exportação e importação `.rdpbackup` com chave derivada por PBKDF2-HMAC-SHA256 (100.000 iterações) e cifra autenticada AES-256-GCM.

---

## 🚀 Funcionalidades

- ⚡ **Três Modos de Conexão**:
  - **Cliente Embutido (`RdpHost.exe`)**: janela própria escura com barra de controles, tela cheia, smart sizing e redimensionamento dinâmico.
  - **Linha de Comando Direta (`mstsc.exe /v`)**: abertura direta sem aviso de arquivo `.rdp` não assinado (usado também automaticamente quando múltiplos monitores estão habilitados).
  - **Arquivo de Perfil (`.rdp`)**: geração temporária com suporte a redirecionamentos avançados e remoção automática ao sair.
- 🎯 **Verificador de Porta TCP (Ping 3389)**: teste em lote concorrente, manual (`F5`) ou periódico configurável.
- 🖥️ **Configurações Avançadas de Tela**: Tela Cheia, resoluções predefinidas, Smart Sizing, múltiplos monitores (`/multimon`) e profundidade de cor.
- 📁 **Organização por Grupos, Favoritos e Tags**: categorização, busca instantânea (`Ctrl + K`), visão em Grade de Cards ou Tabela Densa.
- 🔔 **Bandeja do Sistema e Jump List**: minimização/fechamento para a bandeja, menu dinâmico de recentes e conexões, inicialização com o Windows (`--hidden`), instância única via Mutex/Named Pipe e Jump List nativa da barra de tarefas.
- 🛡️ **Sessão Administrativa (`/admin`) e RD Gateway**.

---

## 🛠️ Arquitetura e Requisitos

- **Interface e Core (Rust + GPUI)**: `src/` usa `gpui-kit` (GPUI com renderização DirectX/DirectWrite), chamadas Win32/COM via crate `windows`, `tray-icon` e `rfd`.
- **Host RDP Embutido (C# / .NET Framework 4.x)**: `native/RdpHost/` contém exclusivamente o host WinForms/ActiveX (`mstscax.dll`), compilado automaticamente pelo `build.rs` via `csc.exe` nativo do Windows para `target/{debug,release}/RdpHost.exe`.

### Requisitos de Build
- Windows 10 ou Windows 11 (x64) com .NET Framework 4.x (já incluso no Windows)
- Toolchain Rust MSVC (`rustc` + Visual Studio Build Tools / C++ MSVC)

### Comandos

```powershell
# Executar em modo desenvolvimento (compila o app Rust e o RdpHost.exe)
cargo run

# Rodar testes automatizados
cargo test

# Verificar lints
cargo clippy --all-targets -- -D warnings

# Gerar binários otimizados em target/release/
cargo build --release
```

Os executáveis gerados ficam em `target/release/`:
- `target/release/windows-rdp-manager.exe`
- `target/release/RdpHost.exe` (deve permanecer ao lado de `windows-rdp-manager.exe` para o modo Cliente Embutido)

As releases publicadas no GitHub Actions incluem o instalador/atualizador one-click `.exe` (Inno Setup em `build/installer.iss`, que atualiza versões instaladas no sistema e migra instalações antigas da v1) e o pacote `-portable.zip`.

---

## 🧪 Servidor RDP de Teste (RDPTest)

Para testar o cliente embutido contra uma conexão RDP real sem precisar de um Windows Server, o projeto inclui a pasta [`RDPTest/`](RDPTest/Dockerfile) com o Dockerfile de um servidor **xrdp** mínimo (Alpine + Openbox + xterm, imagem de **~337 MB**). A senha de teste é passada ao subir o contêiner (não fica gravada na imagem).

**Com `wslc` (nativo do WSL):**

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

Observações:
- O xrdp **não suporta NLA**: a conexão usa TLS com certificado autoassinado, então o aviso de certificado aparece ao conectar.
- O xrdp **não dispara o evento de login concluído** (`OnLoginComplete`) do controle RDP; o estado da sessão é considerado ativo a partir de `OnConnected`.
- Para capturas de tela da sessão, use captura via DXGI/Desktop Duplication: capturas GDI (`BitBlt`/`PrintWindow`) mostram a área do controle RDP em preto, pois ele desenha com aceleração de hardware.

---

## ⌨️ Atalhos de Teclado

- `Ctrl + K`: Focar campo de busca
- `Ctrl + N`: Abrir formulário de nova conexão
- `F5`: Atualizar status de conectividade (ping em lote)
- `Esc`: Fechar modal aberto
- `Duplo Clique`: Conectar imediatamente ao servidor

## Licença

Distribuído sob a licença [MIT](LICENSE.md).
