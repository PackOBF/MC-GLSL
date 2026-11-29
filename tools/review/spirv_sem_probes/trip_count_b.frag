#version 430
layout(location=0) out vec4 o;
layout(location=0) in vec3 v;
uniform int n;
void main(){ float s=0.; for(int i=0;i<=n;i++) s+=v.x; o=vec4(s); }
