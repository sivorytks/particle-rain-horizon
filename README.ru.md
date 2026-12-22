<p align="center">
  <a href="README.md"><img alt="English" src="https://img.shields.io/badge/English-2b2b3a?style=for-the-badge"></a>
  <a href="README.ru.md"><img alt="Русский" src="https://img.shields.io/badge/%D0%A0%D1%83%D1%81%D1%81%D0%BA%D0%B8%D0%B9-7c4dff?style=for-the-badge"></a>
</p>

<p align="center">
  <img src="icon.png" width="128" alt="">
</p>

<h1 align="center">Particle Rain для Horizon</h1>

<p align="center">
  Дождь, снег и песчаные бури из настоящих частиц вместо плоских «занавесок» погоды.<br>
  Неофициальный порт мода <a href="https://modrinth.com/mod/particle-rain">Particle Rain</a> (автор PigCart) на
  <a href="https://playhorizon.dev">Horizon</a>.
</p>

<p align="center">
  <a href="https://github.com/sivorytks/particle-rain-horizon/releases/latest"><b>Скачать</b></a>
</p>

<p align="center">
  <img src="docs/screenshots/night-rain.webp" alt="Ночная гроза над холмом">
</p>

## Скриншоты

![Песчаная буря в движении](docs/screenshots/sandstorm-motion.webp)

![Песчаная буря в пустынной деревне](docs/screenshots/sandstorm.webp)

| Перекати-поле | Снег ночью |
|---|---|
| ![Сухие кусты катятся по пустыне](docs/screenshots/tumbleweeds.webp) | ![Снегопад над долиной ночью](docs/screenshots/snow-night.webp) |

| Деревня ночью | Ливень днём |
|---|---|
| ![Дождь над деревней ночью](docs/screenshots/village-night.webp) | ![Сильный дождь у факела в деревне](docs/screenshots/village-day.webp) |

Потёки дождя на стекле:

![Дождевые струи стекают по стеклу](docs/screenshots/window.webp)

## Что есть в моде

- Все 16 эффектов Particle Rain 4.0.5: дождь, ливень, снег, метель, пыль, дымка песчаной бури, рябь,
  брызги, потёки на стенах, туман, перекати-поле и другие.
- Ветер, порывы, звуки снега и песчаной бури.
- Экраны настроек как в оригинале: команда `/particlerain`. Эффекты можно включать, настраивать,
  добавлять и сбрасывать.
- Английский и русский языки.
- Только клиент: работает на любом сервере.

## Установка

1. Скачайте `particlerain.hmod` из [последнего релиза](https://github.com/sivorytks/particle-rain-horizon/releases/latest).
2. В Horizon Launcher добавьте его в свой инстанс как мод из файла (он попадёт в папку `horizon-mods`).
3. Запустите игру и дождитесь дождя или введите `/weather thunder`.

Собрано под ночную сборку Horizon от 20.12.2026. Для других версий мод, возможно, придётся пересобрать.

## Производительность

При настройках по умолчанию частота кадров в дожде примерно такая же, как без мода. Замеры на ноутбуке
с Ryzen 5 7640HS (встроенная графика), дальность прорисовки 8:

| Сцена | Кадров в секунду |
|---|---|
| Дождь, без мода | 636 |
| Дождь, настройки по умолчанию | 636 |
| Песчаная буря, настройки по умолчанию | 761 |
| Дождь, 4000 частиц | 764 |

По одному прогону в одной точке, у вас цифры будут другими. Java-оригинал не замерялся, поэтому
неизвестно, что из них быстрее.

## Отличия от оригинала

- «Отображать ванильный дождь» и «ванильный снег» возвращают и то и другое вместе.
- Добавленный вами эффект «модель блока» рисуется двумя скрещёнными плоскостями с текстурой блока:
  для растений это годится, для полных блоков нет. Встроенное перекати-поле использует настоящую модель.
- Вспышки в Энде не подсвечивают частицы.
- Настроек «синхронизация реестров» и «не тонировать с шейдерами» нет.
- Поддержка Iris, WindLink, Rain Shield и Mod Menu не перенесена. С шейдерпаками мод не проверялся.

## Сборка

Нужны Rust 1.99.1 и `cargo horizon-mod` из Horizon:

```
cargo horizon-mod build --wasm
```

Готовый мод появится в `target/horizon-mod/particlerain.hmod`. На Windows без инструментов C++ из
Visual Studio установите GNU-тулчейн и запустите `.\build.ps1`.

Изменения эффектов сохраняются в `config/particlerain-particles.json`. Ресурс-пак может менять эффекты
через `assets/particlerain/particles.json`, как в оригинале.

## Авторы и лицензия

Идея, текстуры, звуки, переводы и описания эффектов взяты из
[Particle Rain](https://github.com/PigCart/particle-rain) (автор PigCart), лицензия MIT.
Порт сделал sivorytks вместе с Claude. Он не связан с PigCart и Horizon и не одобрен ими.
Состав тегов `c:` в `src/common_tags.json` взят из общих тегов Fabric API.
Лицензия MIT, см. [LICENSE](LICENSE).
