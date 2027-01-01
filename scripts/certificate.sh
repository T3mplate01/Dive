#!/bin/zsh
# macOS ties permissions to the signature: one lasting certificate keeps them across rebuilds, an ad-hoc one loses them.
set -euo pipefail
umask 077
name="Dive Local Signing"
if security find-certificate -c "$name" >/dev/null 2>&1; then
  echo "$name is already in the keychain"
  exit 0
fi
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
cat > "$t/c.cnf" <<C
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = $name
[ext]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
C
/usr/bin/openssl req -x509 -newkey rsa:2048 -sha256 -days 3650 -nodes -config "$t/c.cnf" -keyout "$t/k.pem" -out "$t/c.pem" 2>/dev/null
export P12=$(/usr/bin/openssl rand -hex 24)
/usr/bin/openssl pkcs12 -export -inkey "$t/k.pem" -in "$t/c.pem" -name "$name" -out "$t/c.p12" -passout env:P12
security import "$t/c.p12" -k "$HOME/Library/Keychains/login.keychain-db" -P "$P12" -x -T /usr/bin/codesign
