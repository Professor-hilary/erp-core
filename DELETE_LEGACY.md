# Retire legacy phone_factory.json

```bash
rm -f tests/fixtures/phone_factory.json
```

`phone_seed` and `product_line` both read:

`tests/fixtures/product_lines/chiefalry_phone.json`

That file already contains everything `phone_factory.json` had, plus `pilot`.
