# Política de privacidade / Privacy policy

**[Português](#português)** · **[English](#english)**

---

## Português

Última atualização: 1º de janeiro de 2027.

O **Windows RDP Manager** é um aplicativo de código aberto que roda no seu computador. Ele não tem conta de usuário, anúncios, telemetria nem servidor próprio. O desenvolvedor não recebe suas conexões, senhas, capturas ou dados de sessão.

### O que fica salvo no seu computador

| Dado | Onde fica | Proteção |
| --- | --- | --- |
| Conexões: nome, grupo, endereço, porta, usuário, domínio, gateway, notas, tags, preferências e data da última conexão | `%APPDATA%\windows-rdp-manager\connections.json` | Texto legível, protegido apenas pelas permissões da sua conta do Windows |
| Senhas das conexões, quando você escolhe salvá-las | No mesmo arquivo | Criptografadas com o Windows DPAPI, vinculadas à sua conta do Windows |
| Configurações, tamanho das janelas, versão usada e estado da verificação de atualizações | `%APPDATA%\windows-rdp-manager` | Texto legível |
| Certificados em que você escolheu confiar: endereço do servidor, impressão digital e data | `%APPDATA%\windows-rdp-manager\trusted_certificates.json` | Texto legível |
| Capturas de tela (PNG) e gravações (AVI, sem som) | `Imagens\Windows RDP Manager` ou a pasta que você escolher | Sem criptografia |
| Backups (`.rdpbackup`) | Onde você salvar | Criptografados com AES-256-GCM e a senha mestra que você definir |
| Arquivos temporários de atualização | Pasta temporária do Windows | Apagados pelo app ao iniciar |

Os nomes e endereços das conexões favoritas e recentes também aparecem na lista de atalhos da barra de tarefas do Windows. Se você ativar "Iniciar com o Windows", o app grava uma entrada de inicialização no registro da sua conta.

### O que é enviado pela rede

- **Ao servidor RDP que você cadastrou, e ao RD Gateway, se houver:** usuário, domínio e senha para autenticação, o nome do seu computador, teclado, mouse e os demais dados da sessão. Com a sessão em foco, atalhos do sistema, como `Alt+Tab` e a tecla `Win`, também podem ser enviados a ela.
- **Área de transferência:** com a opção ativada na conexão (é o padrão), textos, imagens e arquivos copiados podem ser trocados com o computador remoto enquanto a sessão estiver aberta. Você pode desativá-la em cada conexão.
- **Microfone:** nas versões com esse recurso, o áudio só é enviado ao computador remoto se você ativar o microfone. Ele vem desativado.
- **Unidades de disco:** só são compartilhadas se você ativar a opção na conexão. Ela vem desativada. Com ela ativada, o computador remoto pode ler, alterar e apagar arquivos nas unidades escolhidas (ou em todas, se você não escolher) enquanto a sessão estiver aberta, com as permissões da sua conta do Windows.
- **Impressoras:** só são compartilhadas se você ativar a opção na conexão. Ela vem desativada. Com ela ativada, o computador remoto recebe o nome e o driver de todas as impressoras deste computador e pode imprimir nelas enquanto a sessão estiver aberta.
- **Teste de porta:** para mostrar se um servidor está disponível, o app abre uma conexão TCP com o endereço cadastrado, sem enviar credenciais. O teste periódico vem desativado.
- **GitHub:** por padrão, o app procura atualizações ao iniciar e periodicamente, e pode baixá-las e instalá-las. O GitHub recebe seu endereço IP e a versão do app, conforme a [declaração de privacidade do GitHub](https://docs.github.com/pt/site-policy/privacy-policies/github-general-privacy-statement). Nenhum dado das suas conexões é enviado. Você pode desativar isso em Configurações.

As sessões usam criptografia TLS, e o app **valida o certificado do servidor RDP e do RD Gateway**. Se ele não puder ser validado, o que é comum em servidores com certificado autoassinado, a conexão é interrompida antes do envio da senha a esse servidor e o app mostra a impressão digital para você decidir se confia nele. A escolha pode ser lembrada por servidor, e o app avisa se o certificado mudar. Versões até a 1.6.23 aceitavam qualquer certificado.

Os servidores a que você se conecta são administrados por você ou por terceiros, que têm suas próprias regras de privacidade.

### Capturas de tela e gravações

Elas só são feitas quando você pede. As capturas também são copiadas para a área de transferência do Windows e podem chegar a sessões abertas que a compartilhem. O app não envia esses arquivos a nenhum serviço.

### Como apagar seus dados

- Exclua uma conexão no app para remover seus dados, a senha salva e os certificados confiáveis que só ela usava.
- Para remover tudo, desinstale o app e apague `%APPDATA%\windows-rdp-manager`. A desinstalação não apaga essa pasta.
- Capturas, gravações e backups precisam ser apagados onde você os salvou.

### Mudanças e contato

Alterações nesta política são publicadas neste arquivo, com histórico no repositório. Dúvidas podem ser enviadas pelas [issues do projeto](https://github.com/vluzrmos/windows-rdp-manager/issues). Elas são públicas: não inclua senhas nem endereços de servidores.

---

## English

Last updated: January 1, 2027.

**Windows RDP Manager** is an open source application that runs on your computer. It has no user accounts, ads, telemetry or servers of its own. The developer does not receive your connections, passwords, screenshots or session data.

### What is stored on your computer

| Data | Location | Protection |
| --- | --- | --- |
| Connections: name, group, address, port, user name, domain, gateway, notes, tags, preferences and last connection date | `%APPDATA%\windows-rdp-manager\connections.json` | Readable text, protected only by your Windows account permissions |
| Connection passwords, when you choose to save them | Same file | Encrypted with Windows DPAPI, tied to your Windows account |
| Settings, window sizes, version used and update check state | `%APPDATA%\windows-rdp-manager` | Readable text |
| Certificates you chose to trust: server address, fingerprint and date | `%APPDATA%\windows-rdp-manager\trusted_certificates.json` | Readable text |
| Screenshots (PNG) and recordings (AVI, no sound) | `Pictures\Windows RDP Manager` or the folder you choose | Not encrypted |
| Backups (`.rdpbackup`) | Wherever you save them | Encrypted with AES-256-GCM and the master password you set |
| Temporary update files | Windows temporary folder | Deleted by the app on startup |

The names and addresses of favorite and recent connections also appear in the Windows taskbar jump list. If you turn on "Iniciar com o Windows" (start with Windows), the app writes a startup entry to your account's registry.

### What is sent over the network

- **To the RDP server you configured, and the RD Gateway, if any:** user name, domain and password for authentication, your computer name, keyboard and mouse input, and other session data. While a session has focus, system shortcuts such as `Alt+Tab` and the `Win` key may also be sent to it.
- **Clipboard:** when enabled for the connection (the default), copied text, images and files may be exchanged with the remote computer while the session is open. You can turn it off for each connection.
- **Microphone:** in versions with this feature, audio is sent to the remote computer only if you turn the microphone on. It is off by default.
- **Drives:** shared only if you turn the option on for the connection. It is off by default. When on, the remote computer can read, change and delete files on the drives you choose (or on all of them, if you choose none) while the session is open, with your Windows account's permissions.
- **Printers:** shared only if you turn the option on for the connection. It is off by default. When on, the remote computer receives the name and driver of every printer on this computer and can print to them while the session is open.
- **Port check:** to show whether a server is available, the app opens a TCP connection to the configured address, without sending credentials. Periodic checks are off by default.
- **GitHub:** by default, the app checks for updates on startup and periodically, and may download and install them. GitHub receives your IP address and the app version, under the [GitHub Privacy Statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement). No data about your connections is sent. You can turn this off in the app settings.

Sessions use TLS encryption, and the app **validates the certificate of the RDP server and the RD Gateway**. If it cannot be validated, which is common for servers with a self-signed certificate, the connection stops before the password is sent to that server and the app shows the fingerprint so you can decide whether to trust it. Your choice can be remembered for each server, and the app warns you if the certificate changes. Versions up to 1.6.23 accepted any certificate.

The servers you connect to are run by you or by third parties, who have their own privacy practices.

### Screenshots and recordings

They are made only when you ask for them. Screenshots are also copied to the Windows clipboard and may reach open sessions that share it. The app does not upload these files to any service.

### How to delete your data

- Delete a connection in the app to remove its data, saved password and the trusted certificates only it used.
- To remove everything, uninstall the app and delete `%APPDATA%\windows-rdp-manager`. Uninstalling does not delete this folder.
- Screenshots, recordings and backups must be deleted from wherever you saved them.

### Changes and contact

Changes to this policy are published in this file, with its history in the repository. Questions can be sent through the [project issues](https://github.com/vluzrmos/windows-rdp-manager/issues). Issues are public: do not include passwords or server addresses.
