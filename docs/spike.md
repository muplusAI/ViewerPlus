# 2주 기술 검증(spike) / Two-week UI spike

목적: UI 프레임워크를 **Slint(Plan A)** 로 확정할지, **Qt 6(Plan B)** 로 바꿀지 정합니다.
아래 기준 중 **2개 이상을 넘지 못하면** Qt 6로 같은 검증을 반복합니다.
(기준은 계획 문서 `이미지뷰어_개발도구_추천.md` 7절과 같습니다.)

## 통과 기준과 현재 상태

| # | 항목 | 통과 기준 | 상태 | 측정 방법 |
|---|---|---|---|---|
| 1 | 빈 창 + 12MP JPEG 콜드 스타트 | Windows 기준 PC 0.5초 이내 | 🟡 Linux 가상 화면에서 약 0.3초(두 번째 실행), 첫 실행 1.0초. Windows 실측 필요 | `viewerplus 사진.jpg --startup-bench` |
| 2 | 100MP 이미지 확대·이동 | 60fps에 가깝게, 끊김 없음 | 🟡 GPU 없는 가상 화면(소프트웨어 OpenGL)에서 끌기 중 약 45fps. 실제 PC 실측 필요 | `VIEWERPLUS_FPS=1 viewerplus 큰사진.jpg` 후 끌기 |
| 3 | 다음 장 전환(미리 읽기) | 50ms 이내 | 🟡 앞뒤 1장 미리 읽기 구현. 상태 표시줄에 "전환 N ms" 표시 | 폴더에서 → 키 |
| 4 | Display P3 이미지를 P3 모니터에서 정확히 | 사파리·미리보기와 육안 동일 | 🟡 구현: 이미지 ICC(없으면 sRGB) → **창이 있는 모니터의 프로파일**로 변환(lcms2). Windows는 색 관리에 지정된 프로파일, macOS는 디스플레이 ColorSync 프로파일. 창을 다른 모니터로 옮기면 다시 변환. Linux는 아직 sRGB. 맥북 실측 필요 | 맥북에서 사파리와 비교. 모니터 없이 시험: `VIEWERPLUS_DISPLAY_ICC=프로파일.icc` |
| 5 | 끌어놓기, 단축키, 전체 화면, 다중 모니터 고DPI | 모두 동작 | 🟡 끌어놓기·단축키·F11 구현. 100%는 물리 픽셀 기준(고DPI 대응). 다중 모니터 실측 필요 | 수동 |
| 6 | 한국어 UI, 한글 IME 입력 | 조합 중 글자 깨짐 없음 | 🟡 F2 이름 바꾸기 입력창 추가(실제로 파일 이름을 바꿈). Windows·macOS에서 한글 입력 실측 필요 | F2 누르고 한글 입력 |
| 7 | Windows 설치본 크기 | 30MB 이하 | 🟢 Linux 실행 파일 17.6MB(압축 전). Windows 빌드는 CI에서 확인 | CI 산출물 크기 |
| 8 | 스크린리더가 주요 버튼을 읽음 | 기본 버튼 이름 읽힘 | 🟡 버튼마다 접근성 이름 지정. 내레이터/VoiceOver 실측 필요 | 수동 |
| + | 카메라 RAW(DNG 포함) 열기 [2026-12-11 P0로 승격] | DNG·주요 5개사 RAW가 열리고 방향이 맞음 | 🟡 rawler로 구현: 내장 미리보기(긴 변 1600px 이상) 우선, 없으면 기본 현상. 직접 만든 DNG로 자동 테스트 통과. 실제 카메라 파일 확인 필요 | 수동 |
| + | 직접 그린 제목 표시줄(3개 OS) | 이동·최대화·최소화·닫기·크기 조절 | 🟡 구현. Linux X11에서 동작 확인, Windows·macOS·Wayland 실측 필요 | 수동 |

🟢 통과 · 🟡 구현됨, 실측 필요 · ⚪ 아직 · 🔴 실패

## 구조

- `crates/viewerplus-core` — UI와 무관한 코어. 디코딩(`image` 크레이트), 밉맵 피라미드, 확대·이동 계산, 폴더 탐색. 단위 테스트는 모든 CI 러너에서 돌아갑니다. UI가 Qt로 바뀌어도 그대로 씁니다.
- `crates/viewerplus-app` — Slint UI와 실행 파일 `viewerplus`.

### 큰 이미지를 그리는 방식 (기준 2)
1. 디코딩 후 절반씩 줄인 사본(밉맵)을 256px까지 만듭니다(여러 스레드).
2. 확대 배율에 맞는 가장 작은 단계를 고릅니다(화면 1픽셀당 이미지 1픽셀 이상).
3. 그 단계가 4096px 이하면 통째로 한 번만 올리고, 크면 보이는 부분 + 사방 50% 여유만 잘라 올립니다.
4. 이동 중에는 여유 안에 있는 동안 다시 자르지 않고 위치만 바꿉니다. GPU 텍스처 크기 제한도 피합니다.

### 제목 표시줄
`no-frame` 창에 Slint `WindowMoveArea`로 이동, 두 번 클릭으로 최대화, 가장자리 4px에서 winit `drag_resize_window`로 크기 조절. macOS에서는 창 버튼을 왼쪽에 둡니다. 도구 막대를 숨기면(Tab) 위쪽에 마우스를 올릴 때만 창 버튼이 나타납니다.

## 테스트 이미지 만들기

```sh
cargo run --release -p viewerplus-core --example make_test_image -- 4000 3000 test-12mp.jpg
cargo run --release -p viewerplus-core --example make_test_image -- 10000 10000 test-100mp.jpg
```

## 측정 기록

| 날짜 | 환경 | 1: 12MP 시작 | 2: 100MP 이동 | 비고 |
|---|---|---|---|---|
| 2026-12-10 | 클라우드 Linux 컨테이너, 4코어, Xvfb + 소프트웨어 OpenGL | 0.32초 (첫 실행 1.03초) | 약 45fps | 100MP 디코딩 1.3~1.5초, 밉맵 0.12초 |

## 남은 일 (2주 안)
- Windows 10/11 실제 PC에서 기준 1·2·3·5·7·8 측정 (CI 산출물 `viewerplus-spike-Windows` 사용)
- macOS: 제목 표시줄(신호등 버튼 대신 직접 그린 버튼이 괜찮은지), VoiceOver
- 기준 4: 맥북(P3)에서 사파리와 나란히 비교, Windows 넓은 색 영역 모니터 확인, Linux(X11 `_ICC_PROFILE`/colord) 지원
- 기준 6: 이름 바꾸기 입력창으로 한글 IME 실측 (Windows MS 입력기, macOS 두벌식)
- 디코딩 시간: 100MP JPEG 1.3초는 너무 김 → 축소 디코딩(DCT 스케일링)으로 먼저 미리보기 표시 검토

## 수정 기록
- 2026-12-11: Windows에서 창 버튼(최대화·닫기) 글자가 깨짐 → 글꼴 기호 대신 벡터 아이콘으로 그림. 앱 아이콘(V+) 추가: 창·작업 표시줄·exe 파일. RAW/DNG 지원 추가(실행 파일 17.6MB → 25.5MB, Linux 압축 전).

- 2026-12-11: 색 관리 1단계(ICC → sRGB, lcms2), JPEG 등의 EXIF 회전 정보 적용(세로 사진), F2 이름 바꾸기 입력창(한글 IME 확인용), 입력 위젯을 어두운 테마로. 보기용 회전·뒤집기(R/L/H/V, 도구 막대 버튼) — 사용자 요청으로 기본 기능. 이전/다음 버튼을 제목 표시줄에서 빼고, 이미지 영역 좌우 끝에 마우스를 올리면 나타나는 버튼으로 바꿈.
- 2026-12-11: 색 관리 2단계 — 모니터 프로파일 읽기(Windows `GetICMProfileW`, macOS `CGDisplayCopyColorSpace`)와 변환, 모니터 이동 감지. 시험용 P3 프로파일 생성 예제(`make_test_profile`).
- 2026-12-11 (M2 묶음 2): AVIF(rav1d, 8·10비트·투명), JPEG XL(jxl-oxide), SVG·SVGZ(resvg, 긴 변 2048px 이상으로 렌더링), HEIC(Windows WIC + 색 프로파일, macOS ImageIO; Linux는 다음 버전). Windows에서 HEVC 코덱이 없으면 안내와 Microsoft Store 버튼. 움직이는 GIF·APNG·WebP 재생(앞 3프레임 미리 디코딩, 256MB 안이면 모든 프레임 보관, 넘으면 흘려 읽기), Space 일시정지, `,` `.` 프레임 이동. 시험 이미지 13개와 정답 PNG 비교 검사(`crates/viewerplus-core/tests`). 최소 Rust 1.98(avif-decode 요구). 실행 파일 25.5MB → 32.5MB(Linux).
- 2026-12-11 (묶음 3): 아래 썸네일 줄(1만 장 폴더에서 확인, 디스크 캐시 512MB), 정보 패널(I 키: 파일·촬영 정보, GPS 경고와 "지도에서 보기"), JPEG 위치 정보/모든 메타데이터 지우기(재압축 없음, 임시 파일 후 교체), 정렬 5종(설정에 저장).

## 묶음 4 (2026-12-14)
- 설정 화면(Ctrl+,): 일반·보기·색 관리·단축키·개인정보·정보, 검색, 바로 적용. 테마 다크/라이트/OS.
- 화면 글은 영어가 원문, 한국어는 `lang/ko/LC_MESSAGES/viewerplus-app.po`. 언어 기본값은 시스템 따르기.
- 색: PNG `cICP`·`sRGB` 청크, AVIF `colr`(nclx·ICC) 해석. HDR(PQ/HLG)은 아직 SDR 취급.
- 시작 화면, 화면 읽기 프로그램용 이름(정렬·썸네일·설정 항목).

## 알려진 문제
- AVIF 안의 ICC·회전 정보(irot/imir)는 아직 읽지 않습니다(sRGB로 간주). 움직이는 AVIF는 첫 장만 보입니다.
- SVG는 고정 해상도로 한 번 그립니다. 크게 확대하면 흐려질 수 있습니다(확대 시 다시 그리기는 다음 단계).
- 메타데이터 지우기는 JPEG만 됩니다(PNG·WebP·HEIC는 다음 단계). CR3·RAF RAW의 촬영 정보는 아직 읽지 않습니다.
- 가상 화면(Xvfb)에서 휠 한 칸이 두 번 들어옵니다. 실제 마우스에서도 그런지 확인 필요.
- Slint는 GPL-3.0 조건으로 사용합니다(프로젝트가 GPL-3.0-or-later이므로 앱 안 "Slint 사용" 표시 의무 없음).

---

## English summary
The spike decides between Slint (Plan A) and Qt 6 (Plan B). If two or more criteria in the table fail, the same spike is repeated with Qt 6. The core crate (decoding, mip pyramid, view geometry, folder listing) is UI-independent and unit-tested. Large images are drawn from a mip pyramid: small levels are uploaded whole, large ones as a visible crop plus a 50% margin that is reused while panning. First measurements in a cloud Linux container with software OpenGL: 12 MP cold start ≈0.32 s, 100 MP panning ≈45 fps. Real Windows/macOS measurements are still needed; CI uploads a spike build for each OS.
