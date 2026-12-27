; Instalador da ilha para Windows (Inno Setup 6).
; Gerar: .\scripts\windows.ps1 release [-Version X.Y.Z] (ver CLAUDE.md)
; Saída: target\installer\IlhaSetup-<versão>.exe

#define Exe "ilha-windows.exe"
; Versão única no Cargo.toml; vem do executável compilado.
#define Version GetStringFileInfo(SourcePath + "/target/release/" + Exe, "ProductVersion")
#if Version == ""
  #error Compile antes: cargo build --release --locked
#endif
#define AppId "{6F4B2C1E-8A3D-4E7B-9C51-2D0A7E3F9B14}"

[Setup]
AppId={{#AppId}
AppName=Ilha
AppVersion={#Version}
AppVerName=Ilha {#Version}
AppPublisher=Ilha
; Mesma pasta do scripts\windows.ps1: instalar por cima atualiza.
DefaultDirName={localappdata}\Programs\Ilha
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=target\installer
OutputBaseFilename=IlhaSetup-{#Version}
SetupIconFile=assets\ilha.ico
UninstallDisplayIcon={app}\{#Exe}
UninstallDisplayName=Ilha
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "pt"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Tasks]
Name: "startup"; Description: "Iniciar a ilha junto com o Windows"

[Files]
Source: "target\release\{#Exe}"; DestDir: "{app}"; Flags: ignoreversion
; A Poppins vai embutida no .exe; a OFL pede a licença junto.
Source: "assets\fonts\poppins\OFL.txt"; DestDir: "{app}"; DestName: "Poppins-OFL.txt"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Ilha"; Filename: "{app}\{#Exe}"; WorkingDir: "{app}"
Name: "{userstartup}\Ilha"; Filename: "{app}\{#Exe}"; WorkingDir: "{app}"; Tasks: startup

[Run]
Filename: "{app}\{#Exe}"; Description: "Abrir a ilha agora"; Flags: postinstall nowait skipifsilent

[InstallDelete]
; O Inno não apaga atalhos de tarefas desmarcadas: reinstalar sem "Iniciar
; junto com o Windows" tira o atalho que uma instalação anterior criou.
Type: files; Name: "{userstartup}\Ilha.lnk"; Tasks: not startup

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM {#Exe}"; Flags: runhidden; RunOnceId: "FecharIlha"

[UninstallDelete]
; Remove a pasta do programa se ficou vazia (os dados ficam em outra pasta).
Type: dirifempty; Name: "{app}"
; Os dados em %LOCALAPPDATA%\Ilha (tarefas, bandeja, preferências) ficam.

[Code]
// Pede para a ilha encerrar sozinha (ela tira o ícone da bandeja) antes do
// taskkill /F, que fica de reserva.
procedure CloseIsland();
begin
  PostBroadcastMessage(RegisterWindowMessage('IlhaEncerrar'), 0, 0);
  Sleep(1000);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    CloseIsland();
end;

// Já instalada: avisa que é uma atualização (ou reinstalação) e deixa desistir.
function InitializeSetup(): Boolean;
var
  Installed, Question: String;
begin
  Result := True;
  if WizardSilent() or not RegQueryStringValue(HKCU,
    'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#AppId}_is1',
    'DisplayVersion', Installed) then
    Exit;
  if Installed = '{#Version}' then
    Question := 'A Ilha {#Version} já está instalada.' + #13#10#13#10 +
      'Deseja reinstalar? Suas tarefas, a bandeja e as preferências são mantidas.'
  else
    Question := 'A Ilha ' + Installed + ' já está instalada.' + #13#10#13#10 +
      'Deseja atualizar para a versão {#Version}? Suas tarefas, a bandeja e as preferências são mantidas.';
  Result := MsgBox(Question, mbConfirmation, MB_YESNO) = IDYES;
end;

// Atualizando, "Iniciar com o Windows" segue o atalho que existe agora: as
// configurações da ilha também o criam e apagam, e o Inno marcaria de novo a
// escolha da instalação anterior.
var
  StartupChecked: Boolean;

procedure CurPageChanged(CurPageID: Integer);
begin
  if (CurPageID <> wpSelectTasks) or StartupChecked then
    Exit;
  StartupChecked := True;
  if not RegValueExists(HKCU,
    'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#AppId}_is1',
    'DisplayVersion') then
    Exit;
  if FileExists(ExpandConstant('{userstartup}\Ilha.lnk')) then
    WizardSelectTasks('startup')
  else
    WizardSelectTasks('!startup');
end;

// A ilha roda o tempo todo; precisa fechar antes de trocar o executável.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  CloseIsland();
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#Exe}', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Sleep(500);
  Result := '';
end;

[Messages]
; A tradução padrão trata o nome como masculino ("o Ilha").
SetupLdrStartupMessage=Isto instalará a %1. Você deseja continuar?
SetupAppRunningError=O instalador detectou que a %1 está atualmente em execução.%n%nPor favor feche todas as instâncias dela agora, então clique em OK pra continuar ou em Cancelar pra sair.
UninstallAppRunningError=O Desinstalador detectou que a %1 está atualmente em execução.%n%nPor favor feche todas as instâncias dela agora, então clique em OK pra continuar ou em Cancelar pra sair.
PrivilegesRequiredOverrideText1=A %1 pode ser instalada pra todos os usuários (requer privilégios administrativos) ou só pra você.
PrivilegesRequiredOverrideText2=A %1 pode ser instalada só pra você ou pra todos os usuários (requer privilégios administrativos).
WelcomeLabel1=Bem-vindo ao Assistente do Instalador da [name]
SelectDirDesc=Onde a [name] deve ser instalada?
SelectDirLabel3=O instalador instalará a [name] na seguinte pasta.
SelectTasksLabel2=Selecione as tarefas adicionais que você gostaria que o instalador executasse enquanto instala a [name], então clique em Avançar.
ReadyLabel1=O instalador está agora pronto pra começar a instalar a [name] no seu computador.
PreparingDesc=O instalador está se preparando pra instalar a [name] no seu computador.
PreviousInstallNotCompleted=A instalação/remoção de um programa anterior não foi completada. Você precisará reiniciar o computador pra completar essa instalação.%n%nApós reiniciar seu computador execute o instalador novamente pra completar a instalação da [name].
InstallingLabel=Por favor espere enquanto o instalador instala a [name] no seu computador.
FinishedHeadingLabel=Completando o Assistente do Instalador da [name]
FinishedLabelNoIcons=O instalador terminou de instalar a [name] no seu computador.
FinishedLabel=O instalador terminou de instalar a [name] no seu computador. O aplicativo pode ser iniciado selecionando os atalhos instalados.
FinishedRestartLabel=Pra completar a instalação da [name], o instalador deve reiniciar seu computador. Você gostaria de reiniciar agora?
FinishedRestartMessage=Pra completar a instalação da [name], o instalador deve reiniciar seu computador.%n%nVocê gostaria de reiniciar agora?
ConfirmUninstall=Você tem certeza que você quer remover completamente a %1 e todos os seus componentes?
UninstallStatusLabel=Por favor espere enquanto a %1 é removida do seu computador.
UninstalledAll=A %1 foi removida com sucesso do seu computador.
UninstalledMost=Desinstalação da %1 completa.%n%nAlguns elementos não puderam ser removidos. Estes podem ser removidos manualmente.
UninstalledAndNeedsRestart=Pra completar a desinstalação da %1, seu computador deve ser reiniciado.%n%nVocê gostaria de reiniciar agora?
StatusUninstalling=Desinstalando a %1...
ShutdownBlockReasonInstallingApp=Instalando a %1.
ShutdownBlockReasonUninstallingApp=Desinstalando a %1.
UninstallProgram=Desinstalar a %1
LaunchProgram=Iniciar a %1
AutoStartProgram=Iniciar a %1 automaticamente
