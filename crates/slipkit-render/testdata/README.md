# Test fonts

These fonts are test fixtures. They ship with the crate as test data and are not linked
into the library.

## Bundled face stand-in

`IBMPlexMono-Regular.ttf` is a test fixture for a system copy of the bundled family
at weight 400.

- Source: IBM Plex Mono Regular, from google/fonts at commit
  `633f3200539c52ee0aba2dfd7f46921417a81877`
  (`https://github.com/google/fonts/raw/633f3200539c52ee0aba2dfd7f46921417a81877/ofl/ibmplexmono/IBMPlexMono-Regular.ttf`).
- sha256: `6a3412f058c7d8dfd9170c41e85ade48e5156ecb89356110ca57a0a27734af46`.
- Size: 135580 bytes, weight 400, version 2.3. The full face is used as is, with no
  subset step.
- License: SIL Open Font License 1.1, `OFL-IBMPlexMono.txt` in this directory.
  Copyright 2017 IBM Corp.

The bundled `IBMPlexMono-Medium.ttf` and `IBMPlexMono-Bold.ttf` under `../fonts/`
come from the same google/fonts commit.

## Shaped text

`noto-naskh-arabic-subset.ttf` is a test fixture for shaped text.

- Source: Noto Naskh Arabic, variable weight, from google/fonts at commit
  `4662aa00aa3cbe69de11428b65ead922c2ab9683`
  (`https://github.com/google/fonts/raw/4662aa00aa3cbe69de11428b65ead922c2ab9683/ofl/notonaskharabic/NotoNaskhArabic%5Bwght%5D.ttf`).
- Source sha256: `67b5a525a661b607971fbd3f96a81b89d3a768e74534fca84f18ac97e6fab72f`.
- Instance and subset commands, with fontTools 4.69.1:

```sh
export SOURCE_DATE_EPOCH=0
python3 -m fontTools.varLib.instancer 'NotoNaskhArabic[wght].ttf' wght=400 \
    --output=NotoNaskhArabic-Regular.ttf
python3 -m fontTools.subset NotoNaskhArabic-Regular.ttf \
    --text="مرحبا بالعالم مَرْحَبًا بِسْمِ اللَّهِ في جِبَال" \
    --layout-features=ccmp,fina,init,locl,medi,rlig,mark,mkmk,kern \
    --output-file=noto-naskh-arabic-subset.ttf
```

- Subset sha256: `ac309fecd09b12c32f1af13c0f36e2ec30785cdc6740d94de0e6775d3956ca25`.
- Size: 13728 bytes, 18 cmap entries, 1000 units per em.
- The subset keeps the `mark` and `mkmk` GPOS lookups, so the harakat sit where the full
  font places them.
- License: SIL Open Font License 1.1, `OFL-NotoNaskhArabic.txt` in this directory.
  Copyright 2022 The Noto Project Authors (https://github.com/notofonts/arabic).

`SOURCE_DATE_EPOCH=0` fixes the `head.modified` field, so the subset command reproduces the
sha256 above.

## CJK text

`mplus1code-cjk-subset.otf` is a test fixture for Han and kana glyph fallback.

- Source: M PLUS 1 Code Regular from coz-m/MPLUS_FONTS at commit
  `30f3f37e5291142fc55e94e7a9597237c118f0f0`
  (`https://github.com/coz-m/MPLUS_FONTS/raw/30f3f37e5291142fc55e94e7a9597237c118f0f0/fonts/MPLUS1Code/otf/MPLUS1Code-Regular.otf`).
- Source sha256: `3cb3f3570f3c44c0794f99f121067553c6aa86697f4cb37162e21eaf90a6ebef`.
- Subset command, with fontTools 4.69.1:

```sh
export SOURCE_DATE_EPOCH=0
python3 -m fontTools.subset MPLUS1Code-Regular.otf \
    --text="漢字あいうえおアイウエオ" \
    --output-file=mplus1code-cjk-subset.otf
```

- Subset sha256: `81ecbfa692cbec4c7ca8f8b545f8156e178b0bce4b19b6060127ef6bdcb22367`.
- Size: 3624 bytes, 12 cmap entries, 1000 units per em.
- License: SIL Open Font License 1.1, `OFL-MPLUS1Code.txt` in this directory.
  Copyright 2021 The M+ FONTS Project Authors (https://github.com/coz-m/MPLUS_FONTS).

`SOURCE_DATE_EPOCH=0` fixes the `head.modified` field, so the subset command reproduces the
sha256 above.

## Thai text

`noto-sans-thai.ttf` is a test fixture for Thai shaped text and for the sweep
over Thai documents.

- Source: Noto Sans Thai variable, axes `wdth` and `wght`, from google/fonts at
  commit `64fcce14ed3e59cb68c3d225c016c738923ff0dc`
  (`https://github.com/google/fonts/raw/64fcce14ed3e59cb68c3d225c016c738923ff0dc/ofl/notosansthai/NotoSansThai%5Bwdth,wght%5D.ttf`).
- sha256: `5a1c559bb539583c8a1fd99d1c5b9491e5e14478c9cd2bd0970d5c3096cc9ef8`.
- Size: 218652 bytes. The tests set the regular weight, so the variable
  instances they shape are deterministic.
- License: SIL Open Font License 1.1, `OFL-NotoSansThai.txt` in this directory.
  Copyright 2022 The Noto Project Authors.
