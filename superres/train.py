"""Train and export the Molaris 4x dental CBCT display model.
The only examples used here are public STS ROI patches produced by patches.py.
Hold-out results are for simulated resolution loss. Nothing here labels disease.
"""
import argparse
import hashlib
import json
import math
from pathlib import Path
import time
import numpy as np
import torch
from torch import nn
from torch.nn import functional as F

HIDDEN = 48
SCALE = 4
SEED = 17123

def phases(x):
    """Fold each 4x4x4 block into 64 channels, x offset varying fastest."""
    n,c,d,h,w=x.shape
    return x.view(n,c,d//4,4,h//4,4,w//4,4).permute(0,1,3,5,7,2,4,6).reshape(n,64,d//4,h//4,w//4)

def trilinear_kernel():
    x = (torch.arange(4)+0.5)/4-0.5
    a = torch.stack([(-x).clamp_min(0),1.-x.abs(),x.clamp_min(0)],1)
    return torch.einsum("ai,bj,ck->abcijk",a,a,a).reshape(64,1,3,3,3).contiguous()

class Network(nn.Module):
    def __init__(self):
        super().__init__()
        self.layers=nn.Sequential(
            nn.Conv3d(1,HIDDEN,3,padding=1),nn.ReLU(),
            nn.Conv3d(HIDDEN,HIDDEN,3,padding=1),nn.ReLU(),
            nn.Conv3d(HIDDEN,HIDDEN,3,padding=1),nn.ReLU(),
            nn.Conv3d(HIDDEN,HIDDEN,3,padding=1),nn.ReLU(),
            nn.Conv3d(HIDDEN,64,1))
        nn.init.zeros_(self.layers[-1].weight)
        nn.init.zeros_(self.layers[-1].bias)
        self.register_buffer('interp',trilinear_kernel())

    def forward(self,x):
        # One LR voxel corresponds to the centroid of each 4^3 predicted cells.
        base=F.conv3d(x,self.interp,padding=1).float()
        y=base+self.layers(x).float()
        return y - y.mean(dim=1,keepdim=True) + x, base

def load(directory, indices, device):
    data=torch.empty((len(indices)*80,1,64,64,64),device=device,dtype=torch.int16)
    for j,i in enumerate(indices):
        src=np.load(directory/f'patch-{i:02d}.npy',allow_pickle=False)
        assert src.shape==(80,64,64,64) and src.dtype==np.int16
        data[80*j:80*(j+1),0].copy_(torch.from_numpy(src))
    return data

def scaled(x):
    return ((x.float()-600.)/2048.).clamp(-1.,1.5)

def interior(v):
    return v[:,:,4:-4,4:-4,4:-4]

@torch.no_grad()
def evaluate(model, patches, batch=8):
    # Exclude a four-voxel LR margin where convolutions see padding.
    stats=torch.zeros((2,4),dtype=torch.float64,device=patches.device)
    count=0
    model.eval()
    for block in torch.split(patches,batch):
        hr=scaled(block)
        folded=phases(hr)
        lr=folded.mean(1,keepdim=True)
        pred,baseline=model(lr)
        for j,out in enumerate([baseline,pred]):
            diff=interior(out-folded)*2048.
            avg=interior(out.mean(1,keepdim=True)-lr)*2048.
            e=diff.square().mean(dim=(1,2,3,4)).sqrt()
            stats[j,0]+=diff.abs().mean()*len(block)
            stats[j,1]+=diff.square().mean()*len(block)
            stats[j,2]+=(20*torch.log10(4095./e.clamp_min(1.e-6))).sum()
            stats[j,3]=torch.maximum(stats[j,3],avg.abs().max())
        count+=len(block)
    model.train()
    return {label:dict(mae=row[0]/count,rmse=math.sqrt(row[1]/count),mean_patch_psnr_db=row[2]/count,maximum_mean_error=row[3])
            for label,row in zip(['trilinear','cnn'],stats.cpu().tolist())}

@torch.no_grad()
def export(model,out):
    data=bytearray(b"MSR4CNN1")
    for layer in model.layers:
        if not isinstance(layer,nn.Conv3d):
            continue
        for param in (layer.weight,layer.bias):
            # Output features last for a row-major [input tap, output channel] GEMM.
            arr=param.detach().float().cpu().numpy()
            if arr.ndim==5:
                arr=arr.transpose(2,3,4,1,0)
            data+=arr.astype('<f4').tobytes()
    out.joinpath("dental-x4.bin").write_bytes(data)
    # Check Rust output at the centre of a deterministic synthetic example.
    x=torch.arange(11**3,dtype=torch.int64).reshape(1,1,11,11,11)
    x=(((x*349+13)%3700)-800).to(torch.float32)
    reference=model.cpu().eval()(scaled(x))[0][0,:,5,5,5]*2048.+600.
    out.joinpath("test-output.bin").write_bytes(reference.numpy().astype("<f4").tobytes())
    return hashlib.sha256(data).hexdigest()

def train(args):
    torch.manual_seed(SEED)
    torch.set_num_threads(2)
    torch.backends.cudnn.benchmark=False
    torch.backends.cudnn.allow_tf32=True
    device='cuda' if torch.cuda.is_available() else 'cpu'
    print('device',device,'steps',args.steps,'batch',args.batch,flush=True)
    result=args.out
    result.mkdir(exist_ok=False)
    patch=load(args.patches,range(1,17),device)
    valid=load(args.patches,range(17,19),device)
    model=Network().to(device)
    optimizer=torch.optim.AdamW(model.parameters(),lr=0.001,weight_decay=1.e-4)
    sched=torch.optim.lr_scheduler.OneCycleLR(optimizer,max_lr=0.0014,total_steps=args.steps,pct_start=.065,div_factor=7,final_div_factor=20)
    scaler=torch.amp.GradScaler(device,enabled=device=='cuda',init_scale=1024.)
    best=float('inf')
    best_step=0
    history=[]
    start=time.perf_counter()
    print("ready",flush=True)
    for step in range(1,args.steps+1):
        # All coordinate permutations and mirror directions are equally valid.
        perm=[(2,3,4),(2,4,3),(3,2,4),(3,4,2),(4,2,3),(4,3,2)][step%6]
        flip=[a for a in [2,3,4] if ((step//6)>>(a-2))&1]
        idx=torch.randint(len(patch),(args.batch,),device=device)
        hr=scaled(patch[idx]).permute(0,1,*perm).flip(flip)
        gain=0.84+0.34*torch.rand((args.batch,1,1,1,1),device=device)
        offset=0.2*torch.rand_like(gain)-0.1
        target=phases((hr*gain+offset).contiguous())
        low=target.mean(1,keepdim=True)
        # Inject limited coarse-grid noise. Output preserves each observed average.
        noise=torch.rand_like(gain).square()*0.020
        x=low+noise*torch.randn_like(low)
        optimizer.zero_grad(set_to_none=True)
        with torch.autocast(device_type=device,enabled=device=='cuda'):
            y,_=model(x)
            err=interior(y-target)
            # Supervise jumps across former block boundaries directly.
            n,c,d,h,w=err.shape
            fine=err.view(n,4,4,4,d,h,w).permute(0,4,1,5,2,6,3).reshape(n,d*4,h*4,w*4)
            gradient=0.
            for axis in (1,2,3):
                edge=fine.diff(dim=axis).transpose(axis,3)[...,3::4]
                gradient=gradient+edge.abs().mean()+0.8*edge.square().mean()
            loss=err.abs().mean()+0.55*err.square().mean()+0.14*gradient
        scaler.scale(loss).backward()
        scaler.unscale_(optimizer)
        torch.nn.utils.clip_grad_norm_(model.parameters(),1.0)
        scaler.step(optimizer)
        scaler.update()
        sched.step()
        if args.interval:
            # Optional pacing for a shared laptop GPU.
            time.sleep(args.interval)
        if step==1 or step%100==0:
            print(f"step {step} loss {float(loss.detach()):.5f} seconds {time.perf_counter()-start:.1f}",flush=True)
        if step==1 or step%500==0 or step==args.steps:
            metrics=evaluate(model,valid)
            history.append(dict(step=step,validation=metrics))
            score=metrics['cnn']['mae']
            print(f"validation {step} MAE {score:.3f} vs {metrics['trilinear']['mae']:.3f}",flush=True)
            if score<best:
                best=score
                best_step=step
                torch.save(model.state_dict(),result/'best.pt')
    del patch,valid
    model.load_state_dict(torch.load(result/'best.pt',weights_only=True,map_location=device))
    sha=export(model,result)
    metadata=dict(seed=SEED,steps=args.steps,batch_size=args.batch,selected=best_step,sha256=sha,validation_history=history)
    (result/'metrics.json').write_text(json.dumps(metadata,indent=2)+'\n',encoding='ascii')
    print('model',sha,flush=True)
if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("patches",type=Path)
    p.add_argument("out",type=Path)
    p.add_argument("--steps",type=int,default=12000)
    p.add_argument("--batch",type=int,default=12)
    p.add_argument("--interval",type=float,default=0.,help="pause between batches, in seconds")
    train(p.parse_args())
