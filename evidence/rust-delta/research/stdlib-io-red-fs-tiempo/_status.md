# Estado — tema `stdlib-io-red-fs-tiempo`

Ventana: Rust 1.81 → 1.100 (20 versiones). Fuente primaria: `evidence/rust-delta/_raw/versions/*.md`
(copia cruda de `rust-lang/rust/RELEASES.md`). Fase 1 (investigación) cerrada: **20/20 versiones
procesadas**, 44 fichas.

| versión | estado | fichas | notas |
|---|---|---|---|
| 1.81 | procesada | 4 | `fs::exists`, `Duration::abs_diff`, `IoSlice::advance*`, CVE-2024-43402 en `Command` |
| 1.82 | procesada | 2 | `make_mut` para `Path`/`OsStr`; `MSG_NOSIGNAL` illumos/Solaris |
| 1.83 | procesada | 4 | 16 `ErrorKind` nuevos, `BufRead::skip_until`, `PartialEq for ExitCode`, `Duration` const |
| 1.84 | procesada | 2 | `Ipv6Addr::is_unique_local`/`is_unicast_link_local` (SSRF); `std::os::darwin` |
| 1.85 | procesada | 2 | `ErrorKind::CrossesDevices`/`QuotaExceeded`; `env::home_dir` en Windows |
| 1.86 | procesada | 2 | `remove_file` borra solo-lectura en Windows; `io::Cursor` const |
| 1.87 | procesada | 4 | `OsStr::display`; `io::pipe`; `home_dir` sin deprecar; `SocketAddr::set_*` const |
| 1.88 | sin novedades | 0 | todo lo estabilizado cae en otros temas |
| 1.89 | procesada | 4 | `File::{lock,try_lock,lock_shared,unlock}`; `PathBuf::leak`; `Seek for Take`; `TcpStreamExt::quickack` |
| 1.90 | procesada | 2 | `home_dir` con `HOME` vacío; `MSG_NOSIGNAL` en `UnixStream` |
| 1.91 | procesada | 5 | `Duration::from_mins/from_hours`; `Path::file_prefix`/`add_extension`; `PartialEq<str>`; `Ip*Addr::from_octets`; `PathBuf::new` const |
| 1.92 | sin novedades | 0 | todo cae en otros temas |
| 1.93 | procesada | 1 | `Duration::from_nanos_u128` |
| 1.94 | procesada | 1 | `SystemTime` en Windows antes de la época 1601 (confianza media) |
| 1.95 | sin novedades | 0 | todo cae en otros temas |
| 1.96 | sin novedades | 0 | solo un arreglo SGX de `ToSocketAddr` |
| 1.97 | procesada | 2 | `WSAESHUTDOWN` → `BrokenPipe` en Windows; `Send for File` en UEFI |
| 1.98 | procesada | 4 | `Path::is_empty`/`PathBuf::into_string`; `env::Vars` sin `Send`; `CommandArgs: Send`; `File::lock` retirado en Solaris |
| 1.99 | procesada | 2 | `fs::set_times`/`set_times_nofollow`; `Hermit` `unsupported()` |
| 1.100 | procesada | 3 | `ENOTSUP` → `ErrorKind::Unsupported`; `Path::trim_prefix`; `CommandExt::show_window`/`Child::main_thread_handle` |

## Verificación aplicada

- Firmas y semántica confirmadas con `curl` sobre `doc.rust-lang.org/stable/std/...` (páginas de
  `fs::exists`, `BufRead`, `ErrorKind`, `Duration`, `Ipv6Addr`, `Ipv4Addr`, `File`, `Path`,
  `PathBuf`, `SystemTime`, `fs::set_times`): ver la línea `fuente` de cada ficha.
- Único dato con `confianza: media` por nombre de API no confirmado: 1.94
  `SystemTime::checked_sub_duration` (la página estable de `SystemTime` en 1.100 no lista ese
  método con ese nombre).
- Sin acceso al código de webfang (eso es Fase 2): ninguna ficha afirma nada sobre su uso actual.
