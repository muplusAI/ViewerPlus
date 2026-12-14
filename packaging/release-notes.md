<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
**베타판입니다.** 문제나 의견은 [Issues](https://github.com/muplusAI/ViewerPlus/issues)에 남겨 주세요. / **Beta.** Please report problems in [Issues](https://github.com/muplusAI/ViewerPlus/issues).

## 내려받기 / Downloads
| | |
|---|---|
| Windows 10/11 (설치 / installer) | `ViewerPlus-…-windows-x64-setup.exe` |
| Windows (설치 없이 / portable) | `ViewerPlus-…-windows-x64-portable.zip` |
| macOS 11+ (Apple silicon) | `ViewerPlus-…-macos-arm64.dmg` |
| Linux x86_64 | `ViewerPlus-…-linux-x86_64.AppImage` 또는 / or `.tar.gz` |

## 처음 열 때 경고가 나오면 / If a warning appears
베타는 아직 코드 서명이 없어서 경고가 나옵니다. 파일은 이 페이지에서 받은 것이면 안전합니다.
- **Windows**: "Windows의 PC 보호" 창에서 **추가 정보 → 실행**.
- **macOS**: DMG에서 Viewer+를 응용 프로그램 폴더로 끌어 놓은 뒤 열면 막힙니다. **시스템 설정 → 개인정보 보호 및 보안**에서 **그래도 열기**를 누르세요.
- **Linux**: AppImage에 실행 권한을 주세요 (`chmod +x ViewerPlus-*.AppImage`).

The beta is not code-signed yet. On Windows choose **More info → Run anyway**. On macOS, after the first blocked launch, open **System Settings → Privacy & Security → Open Anyway**.

## 기본 이미지 앱으로 정하기 / Make it the default viewer
- **Windows**: 설치 마지막 화면의 "기본 앱 설정 열기"를 켜거나, 설정 → 앱 → 기본 앱 → Viewer+.
- **macOS**: 베타에서는 Finder에서 바로 열기(기본 앱 지정)가 아직 안 됩니다. 앱을 연 뒤 ⌘O 또는 창으로 끌어 놓기로 여세요. 다음 버전에서 고칩니다. / Not yet on macOS in the beta: open files with ⌘O or drag and drop.

## 알려진 제한 / Known limits
- 코드 서명 없음, 자동 업데이트 없음 (앱은 스스로 인터넷에 접속하지 않습니다).
- macOS는 Apple silicon만, Intel 맥은 다음 버전.
- Linux HEIC는 다음 버전.

Viewer+는 무료 오픈소스(GPL-3.0-or-later)입니다. 사용한 오픈소스 목록은 `THIRD-PARTY-LICENSES.html`에 있습니다.
