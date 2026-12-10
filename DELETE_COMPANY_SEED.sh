#!/bin/bash
set -e
cd "$(dirname "$0")"
# After extracting the tarball into the repo root:
rm -f tests/common/company_seed.rs tests/fixtures/company_seed.json
echo "company_seed purged"
