#define AppVersion GetEnv("JPEG_VIEWER_VERSION")
#define TargetArch GetEnv("JPEG_VIEWER_ARCH")
#define BinaryDir GetEnv("JPEG_VIEWER_BINARY_DIR")
#define ProjectRoot AddBackslash(SourcePath) + "..\.."

#if !FileExists(ProjectRoot + "\themes\jpeg-viewer\theme.toml")
  #error JPEG Viewer theme manifest not found: themes\jpeg-viewer\theme.toml
#endif
#if !FileExists(ProjectRoot + "\themes\cosmic\theme.toml")
  #error COSMIC theme manifest not found: themes\cosmic\theme.toml
#endif
#if !FileExists(ProjectRoot + "\themes\gnome\theme.toml")
  #error GNOME theme manifest not found: themes\gnome\theme.toml
#endif
#if !FileExists(ProjectRoot + "\themes\win98\theme.toml")
  #error Win98 theme manifest not found: themes\win98\theme.toml
#endif

#if AppVersion == ""
  #error JPEG_VIEWER_VERSION environment variable is required
#endif
#if TargetArch == ""
  #error JPEG_VIEWER_ARCH environment variable is required
#endif
#if BinaryDir == ""
  #error JPEG_VIEWER_BINARY_DIR environment variable is required
#endif
#if GetEnv("JPEG_VIEWER_FILE_VERSION") == ""
  #error JPEG_VIEWER_FILE_VERSION environment variable is required
#endif

#if TargetArch == "x86"
  #define AllowedArchitectures "x86compatible and not arm64"
#elif TargetArch == "x64"
  #define AllowedArchitectures "x64compatible and not arm64"
  #define Install64BitMode "x64compatible and not arm64"
#elif TargetArch == "ARM64"
  #define AllowedArchitectures "arm64"
  #define Install64BitMode "arm64"
#else
  #error Unsupported JPEG_VIEWER_ARCH; expected x86, x64, or ARM64
#endif

[Setup]
AppId={{A6E7B5D1-2D8A-4B17-9D56-7F7AE5C61C4D}}
AppName=JPEG Viewer
AppVersion={#AppVersion}
AppVerName=JPEG Viewer {#AppVersion}
AppPublisher=MobinWeekend
VersionInfoVersion={#GetEnv("JPEG_VIEWER_FILE_VERSION")}
VersionInfoCompany=MobinWeekend
VersionInfoDescription=JPEG Viewer Setup
VersionInfoProductName=JPEG Viewer
VersionInfoProductVersion={#GetEnv("JPEG_VIEWER_FILE_VERSION")}
VersionInfoCopyright=Copyright (C) MobinWeekend
AppPublisherURL=https://github.com/MobinWeekend/Jpeg-Viewer
AppSupportURL=https://github.com/MobinWeekend/Jpeg-Viewer/issues
AppUpdatesURL=https://github.com/MobinWeekend/Jpeg-Viewer/releases

; Enforce per-user installation. No UAC elevation or administrator password.
PrivilegesRequired=lowest
Uninstallable=yes
DefaultDirName={localappdata}\Programs\JPEG Viewer
DefaultGroupName=JPEG Viewer
DisableProgramGroupPage=yes
UsePreviousAppDir=yes

ArchitecturesAllowed={#AllowedArchitectures}
#if TargetArch != "x86"
ArchitecturesInstallIn64BitMode={#Install64BitMode}
#endif

SetupIconFile=..\..\assets\icons\icon.ico
UninstallDisplayIcon={app}\jpeg_viewer.exe
UninstallDisplayName=JPEG Viewer
LicenseFile=..\..\LICENSE
OutputDir=..\..\dist\windows-installers
OutputBaseFilename=JPEG-Viewer-{#AppVersion}-Windows-Setup-{#TargetArch}

WizardStyle=modern dynamic
Compression=lzma2
SolidCompression=yes
SetupLogging=yes
CloseApplications=yes
CloseApplicationsFilter=jpeg_viewer.exe
RestartApplications=no
ChangesAssociations=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional shortcuts:"; Flags: unchecked
Name: "fileassoc"; Description: "Add JPEG Viewer to Open with for supported images and archives"; GroupDescription: "File integration:"; Flags: unchecked

[Files]
Source: "{#BinaryDir}\JPEG-Viewer-{#AppVersion}-Windows-{#TargetArch}.exe"; DestDir: "{app}"; DestName: "jpeg_viewer.exe"; Flags: ignoreversion
; Use the script's own directory to form absolute source paths. Keep each theme
; in an explicit destination folder so the installer cannot flatten or omit the
; per-theme manifest directories.
Source: "{#ProjectRoot}\themes\jpeg-viewer\*"; DestDir: "{app}\themes\jpeg-viewer"; Flags: recursesubdirs createallsubdirs ignoreversion
Source: "{#ProjectRoot}\themes\cosmic\*"; DestDir: "{app}\themes\cosmic"; Flags: recursesubdirs createallsubdirs ignoreversion
Source: "{#ProjectRoot}\themes\gnome\*"; DestDir: "{app}\themes\gnome"; Flags: recursesubdirs createallsubdirs ignoreversion
Source: "{#ProjectRoot}\themes\win98\*"; DestDir: "{app}\themes\win98"; Flags: recursesubdirs createallsubdirs ignoreversion
Source: "{#ProjectRoot}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#ProjectRoot}\QUICK_START.md"; DestDir: "{app}"; DestName: "GETTING_STARTED.md"; Flags: ignoreversion
Source: "{#ProjectRoot}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\JPEG Viewer"; Filename: "{app}\jpeg_viewer.exe"; WorkingDir: "{userdocs}"
Name: "{autodesktop}\JPEG Viewer"; Filename: "{app}\jpeg_viewer.exe"; Tasks: desktopicon

[Registry]
; One ProgID per format, so that each gets its own Explorer icon. Icons are
; embedded in the executable and addressed by resource ID (see build.rs).
; None of this changes the user's default application.
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "JPEG Viewer"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "GPU-accelerated image viewer"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "JPEG Viewer"; ValueData: "Software\MobinWeekend\JPEG Viewer\Capabilities"; Flags: uninsdeletevalue; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.jpeg"; ValueType: string; ValueName: ""; ValueData: "JPEG image"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.jpeg\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-101"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.jpeg\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.jpg\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.jpeg"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".jpg"; ValueData: "JPEGViewer.jpeg"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.jpeg\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.jpeg"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".jpeg"; ValueData: "JPEGViewer.jpeg"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.jpe\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.jpeg"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".jpe"; ValueData: "JPEGViewer.jpeg"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.png"; ValueType: string; ValueName: ""; ValueData: "PNG image"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.png\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-102"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.png\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.png\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.png"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".png"; ValueData: "JPEGViewer.png"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.gif"; ValueType: string; ValueName: ""; ValueData: "GIF image"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.gif\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-103"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.gif\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.gif\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.gif"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".gif"; ValueData: "JPEGViewer.gif"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.bmp"; ValueType: string; ValueName: ""; ValueData: "BMP image"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.bmp\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-104"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.bmp\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.bmp\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.bmp"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".bmp"; ValueData: "JPEGViewer.bmp"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.webp"; ValueType: string; ValueName: ""; ValueData: "WebP image"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.webp\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-105"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.webp\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.webp\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.webp"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".webp"; ValueData: "JPEGViewer.webp"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.tiff"; ValueType: string; ValueName: ""; ValueData: "TIFF image"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.tiff\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-106"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.tiff\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.tif\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.tiff"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".tif"; ValueData: "JPEGViewer.tiff"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.tiff\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.tiff"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".tiff"; ValueData: "JPEGViewer.tiff"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.avif"; ValueType: string; ValueName: ""; ValueData: "AVIF image"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.avif\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-107"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.avif\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.avif\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.avif"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".avif"; ValueData: "JPEGViewer.avif"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.heif"; ValueType: string; ValueName: ""; ValueData: "HEIF image"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.heif\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-108"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.heif\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.heic\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.heif"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".heic"; ValueData: "JPEGViewer.heif"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.heif\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.heif"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".heif"; ValueData: "JPEGViewer.heif"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.jxl"; ValueType: string; ValueName: ""; ValueData: "JPEG XL image"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.jxl\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-109"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.jxl\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.jxl\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.jxl"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".jxl"; ValueData: "JPEGViewer.jxl"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.svg"; ValueType: string; ValueName: ""; ValueData: "SVG image"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.svg\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-110"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.svg\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.svg\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.svg"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".svg"; ValueData: "JPEGViewer.svg"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.ico"; ValueType: string; ValueName: ""; ValueData: "Windows icon"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.ico\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-111"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.ico\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.ico\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.ico"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".ico"; ValueData: "JPEGViewer.ico"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.tga"; ValueType: string; ValueName: ""; ValueData: "Targa image"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.tga\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-112"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.tga\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.tga\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.tga"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".tga"; ValueData: "JPEGViewer.tga"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.dds"; ValueType: string; ValueName: ""; ValueData: "DirectDraw Surface image"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.dds\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-113"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.dds\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.dds\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.dds"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".dds"; ValueData: "JPEGViewer.dds"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.exr"; ValueType: string; ValueName: ""; ValueData: "OpenEXR image"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.exr\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-114"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.exr\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.exr\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.exr"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".exr"; ValueData: "JPEGViewer.exr"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.hdr"; ValueType: string; ValueName: ""; ValueData: "Radiance HDR image"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.hdr\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-115"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.hdr\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.hdr\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.hdr"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".hdr"; ValueData: "JPEGViewer.hdr"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.qoi"; ValueType: string; ValueName: ""; ValueData: "QOI image"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.qoi\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-116"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.qoi\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.qoi\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.qoi"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".qoi"; ValueData: "JPEGViewer.qoi"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.farbfeld"; ValueType: string; ValueName: ""; ValueData: "Farbfeld image"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.farbfeld\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-117"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.farbfeld\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.ff\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.farbfeld"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".ff"; ValueData: "JPEGViewer.farbfeld"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.pnm"; ValueType: string; ValueName: ""; ValueData: "Netpbm image"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.pnm\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-118"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.pnm\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.pnm\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.pnm"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".pnm"; ValueData: "JPEGViewer.pnm"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.raw"; ValueType: string; ValueName: ""; ValueData: "Camera RAW image"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.raw\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-119"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.raw\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.cr2\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.raw"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".cr2"; ValueData: "JPEGViewer.raw"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.cr3\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.raw"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".cr3"; ValueData: "JPEGViewer.raw"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.nef\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.raw"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".nef"; ValueData: "JPEGViewer.raw"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.nrw\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.raw"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".nrw"; ValueData: "JPEGViewer.raw"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.arw\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.raw"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".arw"; ValueData: "JPEGViewer.raw"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.dng\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.raw"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".dng"; ValueData: "JPEGViewer.raw"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.raf\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.raw"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".raf"; ValueData: "JPEGViewer.raw"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.orf\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.raw"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".orf"; ValueData: "JPEGViewer.raw"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.rw2\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.raw"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".rw2"; ValueData: "JPEGViewer.raw"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.pef\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.raw"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".pef"; ValueData: "JPEGViewer.raw"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.srw\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.raw"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".srw"; ValueData: "JPEGViewer.raw"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.3fr\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.raw"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".3fr"; ValueData: "JPEGViewer.raw"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.fff\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.raw"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".fff"; ValueData: "JPEGViewer.raw"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.iiq\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.raw"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".iiq"; ValueData: "JPEGViewer.raw"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.kdc\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.raw"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".kdc"; ValueData: "JPEGViewer.raw"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.mos\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.raw"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".mos"; ValueData: "JPEGViewer.raw"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.mrw\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.raw"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".mrw"; ValueData: "JPEGViewer.raw"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.rwl\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.raw"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".rwl"; ValueData: "JPEGViewer.raw"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.x3f\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.raw"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".x3f"; ValueData: "JPEGViewer.raw"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.zip"; ValueType: string; ValueName: ""; ValueData: "ZIP archive"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.zip\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-120"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.zip\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.zip\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.zip"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".zip"; ValueData: "JPEGViewer.zip"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.7z"; ValueType: string; ValueName: ""; ValueData: "7z archive"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.7z\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-121"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.7z\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.7z\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.7z"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".7z"; ValueData: "JPEGViewer.7z"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.rar"; ValueType: string; ValueName: ""; ValueData: "RAR archive"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.rar\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-122"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.rar\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.rar\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.rar"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".rar"; ValueData: "JPEGViewer.rar"; Tasks: fileassoc

Root: HKCU; Subkey: "Software\Classes\JPEGViewer.queue"; ValueType: string; ValueName: ""; ValueData: "JPEG Viewer queue"; Flags: uninsdeletekey; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.queue\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,-123"; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.queue\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.jvq\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.queue"; Flags: uninsdeletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\MobinWeekend\JPEG Viewer\Capabilities\FileAssociations"; ValueType: string; ValueName: ".jvq"; ValueData: "JPEGViewer.queue"; Tasks: fileassoc

; Upgrades: remove the old shared entry from Open With. The ProgID itself stays
; so that a default the user already chose keeps working.
Root: HKCU; Subkey: "Software\Classes\.jpg\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.jpeg\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.jpe\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.png\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.gif\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.bmp\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.webp\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.tif\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.tiff\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.avif\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.heic\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.heif\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.jxl\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.svg\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.ico\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.tga\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.dds\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.exr\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.hdr\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.qoi\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.ff\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.pnm\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.cr2\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.cr3\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.nef\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.nrw\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.arw\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.dng\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.raf\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.orf\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.rw2\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.pef\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.srw\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.3fr\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.fff\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.iiq\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.kdc\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.mos\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.mrw\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.rwl\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.x3f\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.zip\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.7z\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\.rar\OpenWithProgids"; ValueType: none; ValueName: "JPEGViewer.Image"; Flags: deletevalue; Tasks: fileassoc
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.Image"; ValueType: string; ValueName: ""; ValueData: "JPEG Viewer image"; Flags: uninsdeletekey; Tasks: fileassoc; Check: HasLegacyProgId
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.Image\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\jpeg_viewer.exe,0"; Tasks: fileassoc; Check: HasLegacyProgId
Root: HKCU; Subkey: "Software\Classes\JPEGViewer.Image\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\jpeg_viewer.exe"" ""%1"""; Tasks: fileassoc; Check: HasLegacyProgId

[Code]
function HasLegacyProgId: Boolean;
begin
  Result := RegKeyExists(HKCU, 'Software\Classes\JPEGViewer.Image');
end;
