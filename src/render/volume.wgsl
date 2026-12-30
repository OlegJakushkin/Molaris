// Orthographic and perspective ray casting through the original stack.
// All positions and step lengths in this shader are in millimetres.
struct Globals {
    inverse_vp: mat4x4f,
    extent: vec4f,       // x, y, z and ray step
    spacing: vec4f,      // x, y, z and shading strength
    clip_min: vec4f,     // lower xyz in mm, lower threshold
    clip_max: vec4f,     // upper xyz in mm, upper threshold
    material: vec4f,     // base RGB and opacity
    options: vec4f,      // mode, label map enabled, isolation, low-resolution preview
    colors: array<vec4f,81>,
}
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var volume: texture_3d<f32>;
@group(0) @binding(2) var filtering: sampler;
@group(0) @binding(3) var labels: texture_3d<f32>;

struct Vertex {
    @builtin(position) pos:vec4f,
    @location(0) ndc:vec2f,
}
@vertex fn vs(@builtin(vertex_index) i:u32)->Vertex{
    let p=vec2f(f32((i<<1u)&2u), f32(i&2u))*2.0-1.0;
    return Vertex(vec4f(p,0.,1.),p);
}
fn sample_at(p:vec3f)->f32{
    return textureSampleLevel(volume,filtering,p/g.extent.xyz+0.5,0.).r;
}
fn mask(p:vec3f)->vec4f{
    if g.options.y<0.5{return vec4f(0.);}
    let uv=clamp(p/g.extent.xyz+0.5,vec3f(0.),vec3f(0.999999));
    let coord=vec3i(uv*vec3f(textureDimensions(labels)));
    let id=u32(textureLoad(labels,coord,0).r*255.+0.5);
    return g.colors[min(id,80u)];
}
fn field(p:vec3f)->f32{
    if g.options.z>0.5{return mask(p).w*3000.;}
    return sample_at(p);
}
// Derive a smooth gradient of one label's occupancy without blending neighbouring
// label numbers. Only evaluate this kernel at the first visible surface, never in air.
fn label_normal(p:vec3f,dir:vec3f)->vec3f{
    let dims=vec3i(textureDimensions(labels));
    let voxel=(p/g.extent.xyz+0.5)*vec3f(dims);
    let cell=vec3i(floor(voxel));
    let id=textureLoad(labels,cell,0).r;
    var diff=vec3f(0.);
    for(var z=-2;z<=2;z++){
        for(var y=-2;y<=2;y++){
            for(var x=-2;x<=2;x++){
                let at=cell+vec3i(x,y,z);
                if all(at>=vec3i(0))&&all(at<dims)&&textureLoad(labels,at,0).r==id{
                    let delta=vec3f(at)+0.5-voxel;
                    let w=max(1.-dot(delta,delta)/6.25,0.);
                    diff-=delta*w*w;
                }
            }
        }
    }
    diff/=g.spacing.xyz;
    return normalize(diff-dir*max(length(diff)*0.075,0.01));
}
fn normal_at(p:vec3f,dir:vec3f)->vec3f{
    if g.options.z>0.5&&g.options.w<0.5{return label_normal(p,dir);}
    let step_mm=max(g.spacing.xyz*1.35,vec3f(0.42));
    let x=vec3f(step_mm.x,0.,0.);
    let y=vec3f(0.,step_mm.y,0.);
    let z=vec3f(0.,0.,step_mm.z);
    let diff=vec3f(field(p-x)-field(p+x),field(p-y)-field(p+y),field(p-z)-field(p+z))/step_mm;
    return normalize(diff-dir*max(length(diff)*0.08,0.1));
}
fn lit(p:vec3f,dir:vec3f,light:vec3f,tone:vec3f,depth:f32,first:bool)->vec3f{
    var n=normal_at(p,dir);
    if dot(n,dir)>0.{n=-n;}
    let diffuse=clamp(dot(n,light)*0.74+0.26,0.,1.);
    let eye=abs(dot(n,dir));
    let glint=pow(max(0.,dot(normalize(light-dir),n)),22.)*0.135;
    let edge=pow(1.-min(1.,eye),3.)*0.14;
    var occlusion=0.;
    if g.options.w<0.5 && g.spacing.w>0.01 && g.options.z<0.5{
        // Short cone samples give thin structures a readable contact shadow.
        for(var i=1.;i<=5.;i+=1.){
            let dist=i*i*0.52;
            let p2=p+light*dist+n*0.28;
            if all(p2>=g.clip_min.xyz)&&all(p2<=g.clip_max.xyz){
                let obs=sample_at(p2);
                if obs<g.clip_max.w{occlusion+=smoothstep(g.clip_min.w-120.,g.clip_min.w+320.,obs)*0.126;}
            }
        }
        occlusion+=smoothstep(g.clip_min.w-140.,g.clip_min.w+220.,sample_at(p+n*1.45))*0.21;
    }
    if g.options.z>0.5&&g.options.w<0.5{
        for(var i=1.;i<=6.;i+=1.){
            let dist=0.4+i*i*0.32;
            let p2=p+light*dist+n*0.46;
            if all(p2>=g.clip_min.xyz)&&all(p2<=g.clip_max.xyz){
                occlusion+=mask(p2).w*0.12;
            }
        }
        occlusion+=mask(p+n*1.2).w*0.22;
    }
    var shading=(0.28+0.61*diffuse+0.18*eye)*(1.-occlusion*g.spacing.w);
    if first{shading=max(shading,0.7);}
    let fade=clamp(1.08-0.42*depth,0.53,1.);
    let ambient=vec3f(0.056,0.072,0.09)*(1.-eye);
    return (tone*shading+glint+edge*vec3f(0.52,0.74,0.9)+ambient)*fade;
}
fn to_local(v:vec3f)->vec3f{return vec3f(v.x,-v.z,v.y);}
@fragment fn fs(v:Vertex)->@location(0) vec4f{
    let backdrop=mix(vec3f(0.033,0.049,0.066),vec3f(0.104,0.139,0.171),clamp(1.0-dot(v.ndc,v.ndc)*0.56+0.17*v.ndc.y,0.,1.));
    let near=g.inverse_vp*vec4f(v.ndc,0.,1.);
    let far=g.inverse_vp*vec4f(v.ndc,1.,1.);
    let o=to_local(near.xyz/near.w);
    let d=normalize(to_local(far.xyz/far.w)-o);
    let inv=1./select(vec3f(0.0000001),d,abs(d)>vec3f(0.0000001));
    let a=(g.clip_min.xyz-o)*inv;
    let b=(g.clip_max.xyz-o)*inv;
    let t0=min(a,b);
    let t1=max(a,b);
    let start=max(max(max(t0.x,t0.y),t0.z),0.);
    let stop=min(min(t1.x,t1.y),t1.z);
    if stop<=start{return vec4f(backdrop,1.);}
    let step=max(g.extent.w,(stop-start)/3200.);
    let mode=g.options.x;
    let thresh=g.clip_min.w;
    let ceiling=g.clip_max.w;
    let focal_scale=max(max(g.extent.x,g.extent.y),g.extent.z);
    let above=to_local((g.inverse_vp*vec4f(0.,1.,0.,0.)).xyz);
    let right=to_local((g.inverse_vp*vec4f(1.,0.,0.,0.)).xyz);
    let light=normalize(-d+normalize(above)*0.81-normalize(right)*0.48);
    var acc=vec3f(0.);
    var alpha=0.;
    var intensity=0.;
    var peak=vec3f(0.);
    var dist=start+step*0.18;
    var hits=0;
    for(var i=0;i<3201;i++){
        if dist>=stop || alpha>0.987 {break;}
        let p=o+dist*d;
        let val=sample_at(p);
        let label=mask(p);
        let tagged=label.w>0.;
        let ok=val>=thresh&&val<=ceiling;
        if tagged||(ok && g.options.z<0.5){
            if mode>=1.5{
                var t=clamp((val-thresh)/max(min(ceiling-thresh,2900.),1.),0.,1.);
                if tagged{t=max(t,0.7);}
                if mode>2.5{
                    intensity+=t*step*0.038;
                }else if t>intensity{
                    intensity=t;peak=label.xyz;
                }
            }else{
                var color=g.material.xyz;
                var coverage=1.;
                let strength=smoothstep(thresh,thresh+520.,val);
                if tagged{
                    color=label.xyz;
                }else if mode<0.5{
                    // A soft transfer at the boundary suppresses isolated, noisy voxels.
                    coverage=0.065+0.935*strength;
                    color=mix(color*vec3f(0.86,0.80,0.73),color,strength);
                }else{
                    coverage=(0.03+0.30*strength)*clamp(step/0.3,0.5,1.6);
                    color=mix(vec3f(0.88,0.41,0.21),color,smoothstep(thresh,thresh+1400.,val));
                }
                if mode<0.5&&g.options.w>0.5{coverage=max(0.6,coverage);}
                let weight=select(coverage*g.material.w,1.,tagged);
                let shade=lit(p,d,light,color,(dist-start)/focal_scale,i==0);
                acc+=(1.-alpha)*shade*weight;
                alpha+=(1.-alpha)*weight;
                hits+=1;
                if hits>100{break;}
            }
        }
        dist+=step;
    }
    if mode>1.5{
        if mode>2.5{intensity=1.-exp(-intensity);}
        let color=select(vec3f(0.95,0.965,1.),peak,dot(peak,peak)>0.);
        return vec4f(mix(backdrop,color,clamp(intensity*(0.6+g.material.w*0.7),0.,1.)),1.);
    }
    return vec4f(acc+backdrop*(1.-alpha),1.);
}
