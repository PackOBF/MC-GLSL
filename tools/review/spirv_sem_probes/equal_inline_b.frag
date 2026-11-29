#version 430
layout(location=0) out vec4 o;
layout(location=0) in vec4 v;
void main(){ float k=v.a>0.5?v.a:1.-v.a; o=vec4(v.rgb*2.*k,v.a); }
