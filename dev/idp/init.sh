#!/bin/sh
# One-shot preparation of the resoc IdP of the development environment (dev/compose.yaml,
# service idp-init, run as root in the mariadb:12.3 image for its openssl). Idempotent: run at
# every `up`, it creates only what is missing and keeps what exists.
#
#   /keys  (volume idp-keys)  the IdP's key files, generated once, owned by the images' user
#                             65532, mode 0400 (the IdP refuses any group or other permission):
#                             jwt.pem (ES256 signing key, P-256 PKCS#8), jwt-rsa.pem (RS256
#                             signing key, RSA 2048 PKCS#8), totp.key (base64 of 32 bytes).
#   /mail  (volume idp-mail)  IDP_MAIL_DIR of the file transport, owned by 65532.
#   /tls   (dev/data/idp-tls) the dev certificate authority (ca.crt, ca.key, kept), the proxy's
#                             certificate for IDP_TLS_SANS (idp.crt, idp.key; issued again when
#                             the names change or it expires within 30 days), and ca-bundle.crt:
#                             the image's Mozilla roots followed by ca.crt, for SSL_CERT_FILE of
#                             the planner server (dev/planner.env.example).
set -eu

sans="${IDP_TLS_SANS:-DNS:localhost,IP:127.0.0.1,IP:::1}"
umask 077

# --- Key files of the IdP
key() { # <file> <command...>
	file="/keys/$1"
	shift
	if [ ! -s "$file" ]; then
		"$@" > "$file.tmp"
		mv "$file.tmp" "$file"
		echo "idp-init: generated $file"
	fi
	chown 65532:65532 "$file"
	chmod 0400 "$file"
}
key jwt.pem openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256
key jwt-rsa.pem openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048
key totp.key sh -c 'head -c 32 /dev/urandom | base64'

# --- Mail directory of the file transport
chown 65532:65532 /mail
chmod 0700 /mail

# --- Dev certificate authority and the proxy's certificate
cd /tls
if [ ! -s ca.key ] || [ ! -s ca.crt ]; then
	openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out ca.key
	openssl req -x509 -new -key ca.key -sha256 -days 3650 \
		-subj "/CN=planner dev IdP CA" \
		-addext "basicConstraints=critical,CA:TRUE,pathlen:0" \
		-addext "keyUsage=critical,keyCertSign,cRLSign" \
		-out ca.crt
	rm -f idp.crt idp.key idp.sans
	echo "idp-init: generated the dev CA /tls/ca.crt"
fi
if [ ! -s idp.crt ] || [ ! -s idp.key ] || [ "$(cat idp.sans 2>/dev/null)" != "$sans" ] \
	|| ! openssl x509 -in idp.crt -noout -checkend 2592000 > /dev/null; then
	openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out idp.key
	printf '%s\n' \
		"basicConstraints=critical,CA:FALSE" \
		"keyUsage=critical,digitalSignature" \
		"extendedKeyUsage=serverAuth" \
		"subjectAltName=$sans" > idp.ext
	openssl req -new -key idp.key -subj "/CN=planner dev IdP" \
		| openssl x509 -req -CA ca.crt -CAkey ca.key -CAcreateserial -sha256 -days 365 \
			-extfile idp.ext -out idp.crt
	rm -f idp.ext
	printf '%s' "$sans" > idp.sans
	echo "idp-init: issued /tls/idp.crt for $sans"
fi
cat /etc/ssl/certs/ca-certificates.crt ca.crt > ca-bundle.crt.tmp
mv ca-bundle.crt.tmp ca-bundle.crt
# The certificates are public: readable by the host account that runs the planner server.
chmod 0644 ca.crt idp.crt ca-bundle.crt
chmod 0755 /tls
