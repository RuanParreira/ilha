# Design system da ilha (Windows)

Os valores e as peças ficam em `src/ds.rs`. As páginas usam
esses nomes em vez de números soltos, para todas terem o mesmo respiro, os
mesmos cantos e os mesmos tons.

## Estrutura de uma página

- Faixa das abas no topo (`TABS`, 40 px).
- Margens da página iguais em todas as abas: `PAGE_TOP` (8) sob as abas e
  `PAGE_BOTTOM` (16) na base, 16 nas laterais. A altura muda por aba
  (`page_size`), as margens não.
- O conteúdo é uma fileira de cartões separados por `GAP` (10). Todo cartão
  preenche a altura da fileira, e o conteúdo dele preenche o cartão.

## Fonte

Poppins (Regular, Medium, SemiBold e Bold), embutida no `.exe`. Os arquivos e
a licença (SIL Open Font License 1.1, `OFL.txt`) ficam em `assets/fonts/poppins/`.
A ilha aponta a fonte da interface do libcosmic para ela ao iniciar (`app::run`),
então todo texto usa a Poppins. Ela é mais larga que a anterior: textos lado a
lado precisam de folga.

## Cores

| Nome | Uso |
|------|-----|
| `accent()` | destaque geral, à escolha do usuário (`Accent`, azul por padrão): aba ativa, dia de hoje, foco de campo, timer |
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

Sobre o vidro (`src/glass`, opção da flutuante), `white()` e `tint()` reforçam sozinhos o
que é translúcido. Usar sempre as duas, em vez de montar a cor com alpha à mão: é o
que mantém textos de apoio e cartões legíveis. Texto colorido usa `colored_ink()`, que
clareia a cor só sobre o vidro. O teto de luz sob o texto é `CALM`, em
`glass.hlsl`.

## Medidas

- `PAD` 14: respiro dentro do cartão, nos quatro lados.
- `GAP` 10: espaço entre cartões.
- Cantos: `RADIUS_CARD` 14, `RADIUS_TILE` 12; chips e pílulas usam metade da altura.
- Texto: `TEXT_DISPLAY` 28, `TEXT_NUMBER` 16, `TEXT_TITLE` 15,
  `TEXT_EMPHASIS` 14, `TEXT_BODY` 13, `TEXT_LABEL` 12, `TEXT_SMALL` 11,
  `TEXT_TINY` 10. Não usar tamanho de texto solto fora dessa escala.
- Título com detalhe embaixo (dois textos empilhados): `line_height(1.2)` nos
  dois e título em semibold. A altura de linha padrão abre um vão entre eles.
- Atalho baixo (`shortcut`): conteúdo centrado na altura, `PAD_SHORT` (12) nas
  laterais.
- Ilha fechada (`PILL_HEIGHT` 32): conteúdo a `PILL_RIGHT` (16) da direita; o
  ícone da esquerda fica concêntrico com a ponta (`pill_padding(lado)`: o
  mesmo recuo de cima e de baixo). Na flutuante, o recuo da
  esquerda é o mesmo da direita.
- Ilha flutuante (opção): 6 px abaixo do topo (`FLOAT_TOP`), pontas redondas e
  os quatro cantos do painel iguais. Fechada sem nada a mostrar, 150 × 32;
  recolhida, 72 × 10 e a 2 px do topo. O vão de cima é invisível, mas recebe o mouse.
  Com a barra de tarefas em cima, fica centrada nela e, na barra fina, mais
  baixa (`native::rest_for`): 26 px numa barra de 32,
  com 124 de largura vazia e 288 com conteúdo (`pill_width`). Recolhida, também fica no
  centro da barra, com 96 × 14 se ela tem a altura padrão.
- Barra de tarefas em cima com os ícones no centro, ou com menos de 30 px: a
  ilha fica embaixo dela, como se a tela começasse ali (`Rest::below`).
- Presa ao topo, a ilha fechada não passa da base de uma barra fina em cima.
  Pílula com menos de 30 px usa capas de 16 px (`pill_art`, `bubble_art`).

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
