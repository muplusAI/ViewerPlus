; SPDX-License-Identifier: GPL-3.0-or-later
; Copyright (C) 2026 ViewerPlus contributors
;
; Windows installer for Viewer+ (plan 6-1), built with Inno Setup 6 in
; .github/workflows/release.yml:
;   iscc /DAppVersion=0.9.0 /DSourceDir=<folder with viewerplus.exe> packaging\windows\viewerplus.iss
;
; Installs per user by default (no administrator prompt), or for all users.
; Registers Viewer+ as an app that can open each image type ("Open with" and
; Settings > Default apps) without taking over the user's current defaults:
; Windows 10/11 only let the user change defaults, so the last page offers
; to open Default apps.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\target\release"
#endif

[Setup]
AppId={{7C1E9A52-3B7D-4C55-9C1E-6A1D2F0B5E11}
AppName=Viewer+
AppVerName=Viewer+ {#AppVersion}
AppVersion={#AppVersion}
AppPublisher=ViewerPlus contributors
AppPublisherURL=https://github.com/muplusAI/ViewerPlus
AppSupportURL=https://github.com/muplusAI/ViewerPlus/issues
DefaultDirName={autopf}\ViewerPlus
DefaultGroupName=Viewer+
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
LicenseFile=..\..\LICENSE
OutputDir=..\..\dist
OutputBaseFilename=ViewerPlus-{#AppVersion}-windows-x64-setup
SetupIconFile=..\..\assets\icon\viewerplus.ico
UninstallDisplayIcon={app}\viewerplus.exe
UninstallDisplayName=Viewer+
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ChangesAssociations=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ko"; MessagesFile: "compiler:Languages\Korean.isl"

[CustomMessages]
en.OpenDefaultApps=Open Windows "Default apps" to make Viewer+ the default image viewer
ko.OpenDefaultApps=Windows "기본 앱" 설정을 열어 뷰어+를 기본 이미지 앱으로 정하기
en.Desktop=Create a desktop shortcut
ko.Desktop=바탕 화면에 바로 가기 만들기
en.ImageFile=Image
ko.ImageFile=이미지
en.AppDescription=Fast, free image viewer for many formats
ko.AppDescription=여러 형식을 빠르게 여는 무료 이미지 뷰어

[Tasks]
Name: "desktopicon"; Description: "{cm:Desktop}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\viewerplus.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\THIRD-PARTY-LICENSES.html"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Viewer+"; Filename: "{app}\viewerplus.exe"
Name: "{autodesktop}\Viewer+"; Filename: "{app}\viewerplus.exe"; Tasks: desktopicon

[Registry]
; The file type Viewer+ offers in "Open with".
Root: HKA; Subkey: "Software\Classes\ViewerPlus.Image"; ValueType: string; ValueName: ""; ValueData: "{cm:ImageFile}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\ViewerPlus.Image\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\viewerplus.exe,0"
Root: HKA; Subkey: "Software\Classes\ViewerPlus.Image\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\viewerplus.exe"" ""%1"""
Root: HKA; Subkey: "Software\Classes\Applications\viewerplus.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "Viewer+"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\viewerplus.exe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\viewerplus.exe"" ""%1"""
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\viewerplus.exe"; ValueType: string; ValueName: ""; ValueData: "{app}\viewerplus.exe"; Flags: uninsdeletekey
; Listed in Settings > Default apps.
Root: HKA; Subkey: "Software\ViewerPlus"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "Viewer+"
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "{cm:AppDescription}"
Root: HKA; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "ViewerPlus"; ValueData: "Software\ViewerPlus\Capabilities"; Flags: uninsdeletevalue
; One line pair per extension (kept in sync with the app by a test in viewerplus-app).
Root: HKA; Subkey: "Software\Classes\.jpg\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".jpg"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.jpeg\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".jpeg"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.jfif\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".jfif"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.png\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".png"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.apng\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".apng"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.gif\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".gif"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.webp\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".webp"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.bmp\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".bmp"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.tif\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".tif"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.tiff\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".tiff"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.ico\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".ico"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.tga\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".tga"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.qoi\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".qoi"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.pbm\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".pbm"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.pgm\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".pgm"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.ppm\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".ppm"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.pnm\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".pnm"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.pam\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".pam"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.avif\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".avif"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.jxl\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".jxl"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.svg\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".svg"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.svgz\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".svgz"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.heic\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".heic"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.heif\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".heif"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.hif\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".hif"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.dng\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".dng"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.cr2\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".cr2"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.cr3\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".cr3"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.crw\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".crw"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.nef\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".nef"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.nrw\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".nrw"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.arw\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".arw"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.srf\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".srf"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.sr2\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".sr2"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.raf\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".raf"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.orf\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".orf"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.rw2\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".rw2"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.rwl\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".rwl"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.pef\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".pef"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.srw\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".srw"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.3fr\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".3fr"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.fff\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".fff"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.iiq\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".iiq"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.erf\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".erf"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.mef\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".mef"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.mos\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".mos"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.mrw\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".mrw"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.dcr\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".dcr"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.kdc\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".kdc"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.dcs\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".dcs"; ValueData: "ViewerPlus.Image"
Root: HKA; Subkey: "Software\Classes\.x3f\OpenWithProgids"; ValueType: string; ValueName: "ViewerPlus.Image"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\ViewerPlus\Capabilities\FileAssociations"; ValueType: string; ValueName: ".x3f"; ValueData: "ViewerPlus.Image"

[Run]
Filename: "{app}\viewerplus.exe"; Description: "{cm:LaunchProgram,Viewer+}"; Flags: nowait postinstall skipifsilent
Filename: "ms-settings:defaultapps"; Description: "{cm:OpenDefaultApps}"; Flags: shellexec postinstall skipifsilent unchecked
