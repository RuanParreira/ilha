# Design system da ilha (Windows)

Os valores e as peças ficam em `apps/ilha-windows/src/ds.rs`. As páginas usam
esses nomes em vez de números soltos, para todas terem o mesmo respiro, os
mesmos cantos e os mesmos tons. Prints das telas anteriores ao redesign ficam
em `docs/legacy/`.

## Estrutura de uma página

- Faixa das abas no topo (`TABS`, 40 px).
- Margens da página iguais em todas as abas: `PAGE_TOP` (8) sob as abas e
  `PAGE_BOTTOM` (16) na base, 16 nas laterais. A altura muda por aba
  (`page_size`), as margens não.
- O conteúdo é uma fileira de cartões separados por `GAP` (10). Todo cartão
  preenche a altura da fileira, e o conteúdo dele preenche o cartão.

## Fonte

Poppins (Regular, Medium, SemiBold e Bold), embutida no `.exe`. Os arquivos e
a licença (SIL Open Font License 1.1, `OFL.txt`) ficam em `data/fonts/poppins/`.
A ilha aponta a fonte da interface do libcosmic para ela ao iniciar (`app::run`),
então todo texto usa a Poppins. Ela é mais larga que a anterior: textos lado a
lado precisam de folga.

## Cores

| Nome | Uso |
|------|-----|
| `BLUE` | destaque geral: aba ativa, dia de hoje, foco de campo, timer |
| `GREEN` | pausa do pomodoro, concluído |
| `AMBER` | esperando o usuário (agents) |

Texto e superfícies são branco com transparência:

| Nome | Alpha | Uso |
|------|-------|-----|
| `INK` | 0.95 | texto principal |
| `INK_DIM` | 0.55 | texto secundário |
| `INK_FAINT` | 0.4 | legendas, fim de semana |
| `CARD_BG` / `CARD_HOVER` | 0.035 / 0.06 | fundo do cartão |
| `CARD_LINE` | 0.05 | borda do cartão |
| `TILE_BG` / `TILE_HOVER` | 0.07 / 0.13 | blocos dentro do cartão |

## Medidas

- `PAD` 14: respiro dentro do cartão, nos quatro lados.
- `GAP` 10: espaço entre cartões.
- Cantos: `RADIUS_CARD` 14, `RADIUS_TILE` 12; chips e pílulas usam metade da altura.
- Texto: `TEXT_TITLE` 15, `TEXT_BODY` 13, `TEXT_SMALL` 11.
- Título com detalhe embaixo (dois textos empilhados): `line_height(1.2)` nos
  dois e título em semibold. A altura de linha padrão abre um vão entre eles.
- Atalho baixo (`shortcut`): conteúdo centrado na altura, `PAD_SHORT` (12) nas
  laterais.

## Peças

- `card`: cartão estático.
- `card_button`: cartão que é um atalho (clareia no hover).
- `tile`: bloco clicável dentro de um cartão, com destaque opcional.
- Em `view.rs`: `output_chip` (chip), `wide_slider` (barra larga), `empty_state`,
  `pill` + `field` (campo de texto).

## Regras que não mudam

- Fade da ilha: texto pela cor com alpha; ícones por `opacity`; fundos com o
  alpha no estilo (ver Armadilhas no `CLAUDE.md`).
- Nada de borda dupla: um cartão não fica dentro de outro cartão.
