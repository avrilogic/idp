# Try it on your own computer

idp with a database and a mailbox that catches every mail, on `localhost`. You need Docker with Compose. The first start builds the image,
which takes some minutes and a few GB of disk.

```sh
git clone https://code.jeanavril.com/jean/idp.git && cd idp
docker compose -f deploy/try.yml up -d --build --wait idp mail
docker compose -f deploy/try.yml exec idp /idp tenant create --host localhost:8860 --name "At home"
docker compose -f deploy/try.yml exec idp /idp account create --host localhost:8860 --email ada@example.org --name "Ada Example" --admin
```

(In Git Bash on Windows, first `export MSYS_NO_PATHCONV=1`, or it takes `/idp` for a folder.)

The last command prints a password, once. Open <http://localhost:8860>, exactly like this and not as `127.0.0.1`: the name decides whose
idp it is, and a passkey belongs to a name.

1. Sign in, and *Add a passkey*. Administering needs a passkey or an app, so *Administration* opens only then.
2. *Administration → People → Invite*: the mail is at <http://localhost:8025>.
3. *Administration → Programs → Add a program → By hand* connects anything that speaks OpenID Connect and runs on `http://localhost:…`;
   its issuer is `http://localhost:8860` ([programs](programs.md)).

The [user guide](user-guide.md) goes on from there. Taking it away again, with all its data:

```sh
docker compose -f deploy/try.yml down --volumes --rmi local
```

For real use: [deployment](deployment.md).
