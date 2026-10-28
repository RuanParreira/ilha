# Ilha

Uma ilha dinâmica para o COSMIC desktop (Rust + libcosmic, layer-shell).

## Instalar / atualizar

```sh
cargo install --path . --locked
cp data/ilha.service ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now ilha.service
```

Depois de mudar o código: `cargo install --path . --locked && systemctl --user restart ilha`.

## Comandos úteis

```sh
systemctl --user status ilha     # está rodando?
journalctl --user -u ilha -f     # logs
systemctl --user stop ilha       # parar agora
systemctl --user disable ilha    # não iniciar mais no login
```

## Relógio do painel

A ilha fica no lugar do relógio do painel. Para tirar o relógio:

```sh
echo 'Some([])' > ~/.config/cosmic/com.system76.CosmicPanel.Panel/v1/plugins_center
```

Para trazer de volta: apague esse arquivo.
