# Testing ZapNG over SSH

The Dockerfile here builds an Ubuntu container that runs an SSH server, for trying ZapNG's SSH features by hand.

Its users `bash`, `zsh` and `fish` each log in to the shell they are named after. `bash` and `zsh` have the password `password`, and `fish` has none.

## Prerequisite

Docker. On macOS, `brew install --cask docker`, then open Docker Desktop once so that the `docker` command is installed.

## Start the container

From the repository's root:

```
docker build -t <IMAGE> app/tests/ssh
docker run -d -p 22:22 <IMAGE>
```

Then connect from ZapNG:

```
ssh bash@localhost
ssh zsh@localhost
```

Port 22 of the host has to be free. Where it is not, publish another port (`-p <PORT>:22`) and connect with `ssh -p <PORT> bash@localhost`.

## Changing the SSH server's configuration

Edit `/etc/ssh/sshd_config` in the container, then run `sudo service ssh restart`. The restart stops the container; start it again with `docker start <CONTAINER>`.
