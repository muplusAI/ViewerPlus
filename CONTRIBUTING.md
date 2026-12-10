# 기여 안내 / Contributing

## 한국어
- 이 프로젝트는 GPL-3.0-or-later입니다. 기여한 코드도 같은 라이선스로 공개됩니다.
- 별도의 기여자 계약(CLA)은 없습니다. 대신 [DCO](https://developercertificate.org/)를 따릅니다: 커밋할 때 `git commit -s`로 `Signed-off-by:` 줄을 붙여 주세요.
- 새 `.rs`, `.slint` 파일 맨 위에 다음 줄을 넣어 주세요:
  ```
  // SPDX-License-Identifier: GPL-3.0-or-later
  ```
- 새 의존성은 GPL-3.0과 호환되는 라이선스여야 합니다(`deny.toml` 참고). GPL-2.0-only 라이브러리는 쓸 수 없습니다.
- 올리기 전에 확인:
  ```sh
  cargo fmt --all
  cargo clippy --workspace --all-targets -- -D warnings
  cargo test --workspace
  cargo deny check
  ```

## English
- The project is GPL-3.0-or-later; contributions are released under the same license.
- No CLA. We use the [DCO](https://developercertificate.org/): sign off each commit with `git commit -s`.
- Start every new `.rs` and `.slint` file with `// SPDX-License-Identifier: GPL-3.0-or-later`.
- New dependencies must be GPL-3.0-compatible (see `deny.toml`). GPL-2.0-only crates cannot be used.
- Before opening a pull request, run the four commands above.
