#version 430
layout(std430,binding=0) buffer B { float v[]; } b;
layout(location=0) out vec4 o;
uniform int i; uniform int j;
void main(){ b.v[j]=2.; float t=b.v[i]; o=vec4(t); }
