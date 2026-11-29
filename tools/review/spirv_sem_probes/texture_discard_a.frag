#version 430
layout(location=0) out vec4 o;
layout(location=0) in vec3 v;
uniform sampler2D s;
void main(){ vec4 t=texture(s,v.xy); if(v.z>0.) discard; o=t; }
