#!/usr/bin/env python3
"""Fait d'une racine (.tar) une image que « docker load » accepte.

    python3 serveur/image/docker.py racine.tar 0.1.0 grenos-serveur-docker.tar.gz

Une image Docker est une archive : la racine, une fiche JSON, un sommaire. Pas
besoin de Docker pour la faire. /dev est écarté : Docker fournit le sien.
"""
import datetime
import gzip
import hashlib
import io
import json
import os
import sys
import tarfile
import tempfile

source, version, sortie = sys.argv[1:4]
date = datetime.datetime.fromtimestamp(int(os.environ.get("SOURCE_DATE_EPOCH", "0")) or datetime.datetime.now().timestamp(), datetime.timezone.utc)

with tempfile.NamedTemporaryFile(suffix=".tar") as couche:
    with tarfile.open(source) as de, tarfile.open(couche.name, "w", format=tarfile.PAX_FORMAT) as vers:
        for m in de:
            nom = m.name.removeprefix("./")
            if nom.startswith("dev/") or m.isdev():
                continue
            vers.addfile(m, de.extractfile(m) if m.isreg() else None)
    empreinte = hashlib.file_digest(open(couche.name, "rb"), "sha256").hexdigest()
    fiche = json.dumps({
        "architecture": "amd64", "os": "linux", "created": date.isoformat(),
        "config": {
            "Entrypoint": ["/usr/bin/grenserveur", "conteneur"],
            "Env": ["PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin", "LANG=C.UTF-8", "GRENOS_CONTENEUR=1"],
            "ExposedPorts": {"22/tcp": {}, "47812/tcp": {}},
            "Volumes": {"/etc/grenos-serveur": {}, "/srv/stockage": {}},
            "WorkingDir": "/root",
            "Labels": {"org.opencontainers.image.title": "grenOS Serveur", "org.opencontainers.image.version": version,
                       "org.opencontainers.image.source": "https://github.com/Grenofar/grenOS"},
        },
        "rootfs": {"type": "layers", "diff_ids": ["sha256:" + empreinte]},
        "history": [{"created": date.isoformat(), "created_by": "serveur/image/construire.sh"}],
    }).encode()
    nom_fiche = hashlib.sha256(fiche).hexdigest() + ".json"
    sommaire = json.dumps([{"Config": nom_fiche, "RepoTags": [f"grenos-serveur:{version}", "grenos-serveur:latest"], "Layers": [empreinte + "/layer.tar"]}]).encode()
    with gzip.GzipFile(sortie, "wb", compresslevel=9, mtime=int(date.timestamp())) as z, tarfile.open(fileobj=z, mode="w|") as image:
        def poser(nom, contenu):
            i = tarfile.TarInfo(nom)
            i.size, i.mode = len(contenu), 0o644
            image.addfile(i, io.BytesIO(contenu))
        image.add(couche.name, empreinte + "/layer.tar", filter=lambda i: (setattr(i, "uid", 0), setattr(i, "gid", 0), setattr(i, "uname", ""), setattr(i, "gname", ""), setattr(i, "mode", 0o644), i)[-1])
        poser(nom_fiche, fiche)
        poser("manifest.json", sommaire)
print(sortie, os.path.getsize(sortie) // 1000000, "Mo")
