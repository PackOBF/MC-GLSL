#version 430
layout(std430,binding=0) buffer B { float v[]; } b;
layout(location=0) out vec4 o;
uniform int i; uniform int j;
void main(){ float t=b.v[i]; b.v[j]=2.; o=vec4(t); }
