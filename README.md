# jp-matrix-wallpaper

Papel de parede animado de chuva de katakana e números, em branco sobre preto, para
compositores Wayland com `wlr-layer-shell` (como o COSMIC). Renderiza em software, em
todos os monitores, redesenhando apenas o que muda.

## Instalação

```sh
cargo build --release
install -Dm755 target/release/matrix-wallpaper ~/.local/bin/matrix-wallpaper
```

Requer uma fonte com katakana. Por padrão, usa a Noto Sans CJK encontrada por `fc-match`.

## Uso

```sh
matrix-wallpaper
matrix-wallpaper --fps 30 --font-size 22 --outputs eDP-1,HDMI-A-1
```

| Opção | Descrição | Padrão |
| --- | --- | --- |
| `--fps <N>` | Quadros por segundo (1 a 240) | `24` |
| `--font-size <PX>` | Tamanho da fonte em pixels lógicos (6 a 200) | `18` |
| `--color <HEX>` | Cor única dos caracteres (`RRGGBB`) | `ffffff` |
| `--density <D>` | Fração das colunas ativas (0.01 a 1) | `0.9` |
| `--font <ARQUIVO>` | Fonte TTF, OTF ou TTC | Noto Sans CJK |
| `--outputs <LISTA>` | Monitores separados por vírgula | todos |

Para encerrar, use `Ctrl+C` ou `pkill -x matrix-wallpape` (o Linux corta o
nome do processo em 15 caracteres).
