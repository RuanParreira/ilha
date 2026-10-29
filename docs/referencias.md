# Referências

Projetos estudados antes de começar. Nenhum código foi copiado; só ideias.

| Projeto | Stack / licença | O que aproveitamos | Por que não foi base |
|---|---|---|---|
| [cr3eperall/dynisland](https://github.com/cr3eperall/dynisland) | Rust + GTK4 + gtk4-layer-shell, MIT | Ideia de modos compacto/expandido e módulos | Parado desde 08/2025, GTK4 (não libcosmic), config instável |
| [berelels/lydia](https://github.com/berelels/lydia) | Electron, licença de uso pessoal | Referência de UX e lista de funções | Licença não permite base de outro projeto; Electron não usa layer-shell; COSMIC não suportado |
| [mavxa/DynamicGlacier](https://github.com/mavxa/DynamicGlacier) | Quickshell/QML, MIT | — | Focado em Hyprland, QML não combina com COSMIC |
| [vorssaint/vorssaint-utils](https://github.com/vorssaint/vorssaint-utils) | Swift (macOS), GPL-3.0 | Visual: cards escuros, player com capa grande e brilho, página de agentes de IA | Só inspiração visual; GPL e outra plataforma |
| [NotchNook](https://getnotchnook.com/pt-br/) | macOS, proprietário | Visual limpo da ilha fechada; hover que alarga a ilha e aumenta a capa | Só inspiração visual; proprietário e outra plataforma |
| [pop-os/cosmic-osd](https://github.com/pop-os/cosmic-osd) | libcosmic, GPL | Padrão de layer surface com libcosmic | — (referência de API) |
| [pop-os/cosmic-notifications](https://github.com/pop-os/cosmic-notifications) | libcosmic, GPL | `no_main_window` + `get_layer_surface` | — (referência de API) |

Se algum dia copiar código do dynisland (MIT), manter o aviso `Copyright (c) 2024 cr3eperall` e o texto da licença MIT num `THIRD_PARTY_NOTICES.md`. Não copiar de cosmic-osd/cosmic-notifications (GPL) sem licenciar o projeto como GPL.
