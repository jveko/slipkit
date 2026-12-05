# Shaped-text test font

`noto-naskh-arabic-subset.ttf` is a test fixture for shaped text. It ships with the crate
as test data and is not linked into the library.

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
