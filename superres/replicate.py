"""Audit similar files and evaluate the fixed release on supplementary public inputs."""
import argparse
import hashlib
import itertools
import json
from pathlib import Path
from urllib.request import urlopen

import nibabel as nib
import numpy as np
import torch

from evaluate import read_weights, performance
from fetch import BASE, digest

HERE = Path(__file__).resolve().parent


def verified(path, expected):
    if digest(path) != expected:
        raise ValueError(f"Unexpected input at {path.name}")
    return np.asarray(nib.load(path).dataobj)


def coarse(volume):
    if volume.shape != (512,512,400):
        raise ValueError("Unexpected example size")
    return volume.reshape(32,16,32,16,25,16).mean((1,3,5), dtype=np.float32)


def variants(x):
    for t in (x, x.transpose(1,0,2)):
        for a,b,c in itertools.product((-1,1),repeat=3):
            yield t[::a,::b,::c].ravel()


def nearest(name, table, exclude=()):
    keys=[k for k in table if k!=name and k not in exclude]
    other=np.stack([table[k].ravel() for k in keys])
    changes=np.stack(list(variants(table[name])))
    corr=np.corrcoef(np.vstack([other,changes]))[:len(keys),len(keys):]
    choice,transformation=np.unravel_index(np.nanargmax(corr),corr.shape)
    return {"id":keys[choice],"similarity":float(corr[choice,transformation])}


def sample(volume,i):
    v=volume.transpose(2,1,0)
    bright=np.argwhere(v[::4,::4,::4] >= 950)*4
    rng=np.random.default_rng(17123+i)
    output=[]
    for _ in range(80):
        q=bright[rng.integers(len(bright))]+rng.integers(-11,12,size=3)
        a=np.clip(q-32,0,np.array(v.shape)-64)
        output.append(v[tuple(slice(j,j+64) for j in a)])
    x=np.stack(output)
    if x.min() < -32768 or x.max()>32767:
        raise ValueError("Unexpected intensity range")
    return torch.from_numpy(x.astype(np.int16))[:,None]


def main():
    cli=argparse.ArgumentParser()
    cli.add_argument("root",type=Path,help="Previously downloaded labelled STS-Tooth directory")
    cli.add_argument("output",type=Path)
    cli.add_argument("--fetch",action="store_true",help="Download the additional pinned public examples")
    args=cli.parse_args()
    torch.set_num_threads(3)
    torch.backends.cudnn.allow_tf32=False
    model,sha=read_weights()
    device="cuda" if torch.cuda.is_available() else "cpu"
    model=model.to(device)
    table={}
    manifest=json.loads((HERE/"manifest.json").read_text("ascii"))
    for category,i,hashcode in manifest:
        if category=="Image":
            table[f"L{i:03d}"]=coarse(verified(args.root/category/f"ROI_L_{i:03d}.nii.gz",hashcode))
    labelled={name:nearest(name,table) for name in table}
    extra=json.loads((HERE/"extra-inputs.json").read_text("ascii"))
    additional={}
    keep=[]
    patches=[]
    for item in extra:
        name=item["name"]
        idx=int(Path(name).name[6:9])
        if name!=f"ROI/Unlabeled/Image/ROI_U_{idx:03d}.nii.gz" or idx not in (1,2,3,4,105,106,107,108):
            raise ValueError("Unexpected input name")
        path=args.root/name
        if not path.exists() and args.fetch:
            path.parent.mkdir(parents=True,exist_ok=True)
            url=BASE.removesuffix("ROI/Labeled/")+name
            with urlopen(url,timeout=150) as response:
                data=response.read()
            if hashlib.sha256(data).hexdigest()!=item["sha256"]:
                raise ValueError("Unexpected download")
            with path.open("xb") as stream:
                stream.write(data)
            del data
        volume=verified(path,item["sha256"])
        key=f"U{idx:03d}"
        table[key]=coarse(volume)
        match=nearest(key,table)
        additional[key]=match
        if match["similarity"]<0.98:
            keep.append(key)
            patches.append(sample(volume,idx))
        del volume
    if not patches:
        raise ValueError("No eligible inputs")
    obs=torch.cat(patches).to(device)
    runs=[performance(model,obs,sigma) for sigma in (0,40)]
    result=dict(sha256=sha,labelled=labelled,additional=additional,cutoff=0.98,volume_ids=keep,experiments=runs)
    with args.output.open("x",encoding="ascii") as f:
        json.dump(result,f,indent=2)
        f.write("\n")
    print("Largest labelled correlation",max(row["similarity"] for row in labelled.values()))
    print(additional)
    print("Included",keep)
    for record in runs:
        print(record["pooled"])


if __name__=="__main__":
    main()
