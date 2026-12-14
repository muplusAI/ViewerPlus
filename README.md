# 뷰어+ (Viewer+)

**여러 형식의 이미지를 쉽게 여는 오픈소스 이미지 뷰어**
*An open-source image viewer that opens many formats easily.*

> 현재 상태: **기술 검증(spike) 단계**입니다. 아직 일반 사용자용 배포본은 없습니다.
> Status: **technical spike**. There is no release for end users yet.

[한국어](#한국어) · [English](#english)

---

## 한국어

### 무엇을 만드나요
- Windows 10 이상, macOS, Linux에서 동작하는 빠르고 가벼운 이미지 뷰어
- 카메라 RAW(DNG, CR2/CR3, NEF, ARW, RAF 등)를 기본으로 엽니다
- JPEG, PNG, GIF, WebP, AVIF, JPEG XL, SVG, TIFF 등 로열티 없는 형식은 앱에 내장한 디코더로 열고, HEIC처럼 특허 문제가 있는 형식은 운영체제 코덱으로 엽니다
- 이후 버전에서 디자이너·검수 작업을 위한 비교·픽셀 검사 기능을 같은 무료 앱에 넣습니다
- 회사를 포함해 누구나 무료로 쓰는 완전한 오픈소스이며, 후원으로 운영합니다

### 기술 스택
Rust(코어) + [Slint](https://slint.dev)(UI). UI 프레임워크는 2주 기술 검증 뒤 확정하며, 기준을 넘지 못하면 Qt 6로 바꿉니다. 자세한 내용은 [docs/spike.md](docs/spike.md)를 보세요.

### 설치
[Releases](https://github.com/muplusAI/ViewerPlus/releases)에서 Windows 설치 파일(또는 설치 없는 zip), macOS DMG, Linux AppImage를 받으세요. 베타는 코드 서명이 없어 처음 열 때 경고가 나옵니다. 여는 방법은 릴리스 안내에 있습니다.

### 직접 빌드하기
1. [Rust](https://rustup.rs) 안정 버전(1.98 이상)을 설치합니다.
2. Linux에서는 `libfontconfig1-dev`, `libxkbcommon-dev`, `nasm` 패키지가 필요합니다. Windows(x64)에서는 [NASM](https://www.nasm.us)을 설치해 PATH에 넣어 주세요(AV1 디코더용).
3. 실행:
   ```sh
   cargo run --release -p viewerplus-app -- 사진.jpg
   ```

### 단축키 (검증용 빌드)
| 키 | 동작 |
|---|---|
| Ctrl+O | 열기 (파일을 창에 끌어다 놓아도 됩니다) |
| Ctrl+0 / Ctrl+1 | 화면 맞춤 / 실제 크기(100%) |
| + / − , 마우스 휠 | 확대 / 축소 |
| 마우스 끌기, 방향키(확대 중) | 이동 |
| ← → (화면에 맞을 때), PageUp/PageDown, Space | 이전 / 다음 이미지 |
| Space (움직이는 이미지) | 재생 / 일시정지 |
| , / . (움직이는 이미지) | 한 프레임 뒤로 / 앞으로 |
| Home / End | 첫 / 마지막 이미지 |
| Enter, 더블클릭 | 전체 화면 |
| B | 배경색 바꾸기(체커보드·검정·회색·흰색) |
| K | 다음 사진에서 배율 유지 켜기/끄기 |
| R / L (또는 ] / [) | 오른쪽 / 왼쪽으로 90° 회전 (보기 전용) |
| H / V | 좌우 / 상하 뒤집기 (보기 전용) |
| I | 정보 패널(카메라·촬영 정보·위치) 열기/닫기 |
| F2 | 파일 이름 바꾸기 |
| Tab | 도구 막대 숨기기(몰입 모드) |
| F11 | 전체 화면 |

### 기여하기
[CONTRIBUTING.md](CONTRIBUTING.md)를 보세요. 커밋에 `Signed-off-by`(DCO)를 붙여 주세요.

### 라이선스
[GPL-3.0-or-later](LICENSE). 모든 소스 파일에 SPDX 표기가 있습니다. 의존성은 GPL-3.0과 호환되는 라이선스만 허용하며 CI에서 `cargo-deny`로 검사합니다.

---

## English

### What it is
- A fast, lightweight image viewer for Windows 10+, macOS and Linux
- Camera RAW files (DNG, CR2/CR3, NEF, ARW, RAF, …) open out of the box
- Royalty-free formats (JPEG, PNG, GIF, WebP, AVIF, JPEG XL, SVG, TIFF, …) are decoded by built-in decoders; patent-encumbered formats such as HEIC are opened through the operating system's codecs
- Later versions add compare and pixel-inspection tools for designers and reviewers, in the same free app
- Fully open source and free for everyone, including companies; funded by donations

### Tech stack
Rust core + [Slint](https://slint.dev) UI. The UI toolkit is confirmed after a two-week spike; if Slint misses the criteria, Qt 6 is the fallback. See [docs/spike.md](docs/spike.md).

### Install
Get the Windows installer (or portable zip), macOS DMG or Linux AppImage from [Releases](https://github.com/muplusAI/ViewerPlus/releases). The beta is not code-signed; the release notes explain how to open it. Maintainers: pushing a tag such as `v0.9.0-beta.1` builds all three in `.github/workflows/release.yml` and creates a draft release.

### Building
1. Install stable [Rust](https://rustup.rs) (1.98 or newer).
2. On Linux, install `libfontconfig1-dev`, `libxkbcommon-dev` and `nasm`. On Windows (x64), install [NASM](https://www.nasm.us) and add it to PATH (used by the AV1 decoder).
3. Run:
   ```sh
   cargo run --release -p viewerplus-app -- photo.jpg
   ```

### Shortcuts (spike build)
| Key | Action |
|---|---|
| Ctrl+O | Open (or drop a file on the window) |
| Ctrl+0 / Ctrl+1 | Fit to window / actual size (100%) |
| + / −, mouse wheel | Zoom in / out |
| Mouse drag, arrow keys (when zoomed in) | Pan |
| ← → (when the image fits), PageUp/PageDown, Space | Previous / next image |
| Space (animated image) | Play / pause |
| , / . (animated image) | One frame back / forward |
| Home / End | First / last image |
| Enter, double-click | Full screen |
| B | Cycle background (checkerboard, black, gray, white) |
| K | Keep zoom on the next image on/off |
| R / L (or ] / [) | Rotate right / left 90° (view only) |
| H / V | Flip horizontal / vertical (view only) |
| I | Show/hide the info panel (camera, exposure, location) |
| F2 | Rename file |
| Tab | Hide toolbars (immersive mode) |
| F11 | Full screen |
| Ctrl+, | Settings (theme, language, colour, privacy) |

### Translations
The interface text is English. Korean lives in `crates/viewerplus-app/lang/ko/LC_MESSAGES/viewerplus-app.po`, shared by the Slint UI (`@tr()`) and the Rust code (`i18n::t()`). To add strings from `app.slint`, run `slint-tr-extractor --no-default-translation-context crates/viewerplus-app/ui/app.slint -o new.pot` and merge.

### Contributing
See [CONTRIBUTING.md](CONTRIBUTING.md). Please sign off your commits (DCO).

### License
[GPL-3.0-or-later](LICENSE). Every source file carries an SPDX identifier. Dependencies must use GPL-3.0-compatible licenses; CI enforces this with `cargo-deny`.
