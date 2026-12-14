# Linux development container

The Dockerfile in this directory builds a Debian Sid container for building and running ZapNG for Linux on a Mac. ZapNG's window is shown on the Mac through XQuartz.

## Prerequisites

* Docker (for example Docker Desktop)
* [XQuartz](https://www.xquartz.org/), set up as follows:
  * Turn on indirect GLX: `defaults write org.xquartz.X11 enable_iglx -bool true`.
  * On the Security tab of its settings, turn on "Allow connections from network clients", then restart XQuartz.

## Setup

Run these from the repository's root. Build the image:

```
docker build -t <IMAGE> -f docker/linux-dev/Dockerfile .
```

Start the container, with `<SOURCE_DIR>` being this repository or a directory above it:

```
docker run -d -p 127.0.0.1:22:22/tcp -v <SOURCE_DIR>:/src -v $HOME/.ssh:/home/dev/.ssh <IMAGE>
```

The container's SSH server is then on port 22 of the Mac and `<SOURCE_DIR>` at `/src`. Git in the container uses your SSH keys.

## Usage

Each time XQuartz starts, let the container connect to it:

```
xhost +localhost
```

Log in to the container (the user is `dev`, its password `password`) and go to the repository under `/src`:

```
ssh dev@localhost
cd /src/<REPOSITORY>
```

The first time, install the libraries ZapNG needs:

```
sudo apt update
./script/linux/install_runtime_deps
```

Build and run ZapNG:

```
./script/run
```

Cargo writes its output to `/home/dev/cargo-output` in the container, so removing the container removes the build.
