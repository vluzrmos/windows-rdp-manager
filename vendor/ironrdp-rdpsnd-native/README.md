# ironrdp-rdpsnd-native (cópia local)

Cópia de [`crates/ironrdp-rdpsnd-native`](https://github.com/Devolutions/IronRDP/tree/625bac8a763b19f8b96c9446ea6b2209c6c7ddcd/crates/ironrdp-rdpsnd-native)
do IronRDP (MIT OR Apache-2.0), usada no lugar do original pelo `[patch]` do `Cargo.toml` da raiz.

Ela existe porque o `ironrdp-client` cria os canais de áudio internamente e só repassa o nome do dispositivo: não há
como mudar volume, mudo ou microfone de uma sessão já aberta. O que muda em relação ao original:

- `src/control.rs` (novo): `SessionAudioControl` (mudo, volume e microfone de uma sessão) e os dispositivos preferidos
  do aplicativo (`set_preferred_device`). O controle chega ao backend pelo campo de nome do dispositivo, como um token.
- `src/device.rs`: `DeviceSelector::Session`, que segue o dispositivo preferido e cai no padrão do Windows quando ele
  não está conectado.
- `src/cpal.rs`: aplica o volume/mudo da sessão às amostras.
- `src/capture.rs`: com o microfone desativado, não abre o dispositivo local e envia silêncio ao servidor.

Ao atualizar o IronRDP no `Cargo.lock`, compare esta pasta com a versão nova do original. Os testes ficam em
`tests/audio_tests.rs`, na raiz.
