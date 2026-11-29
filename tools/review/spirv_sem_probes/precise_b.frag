#version 430
layout(location=0) out vec4 o;
layout(location=0) in vec3 v;
void main(){ float x=v.x*v.y+v.z; o=vec4(x); }
