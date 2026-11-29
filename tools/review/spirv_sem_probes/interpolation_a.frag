#version 430
layout(location=0) out vec4 o;
layout(location=0) flat in vec3 v;
void main(){ o=vec4(v,1); }
