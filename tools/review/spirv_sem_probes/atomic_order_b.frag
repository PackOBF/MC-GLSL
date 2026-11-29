#version 430
layout(std430,binding=0) buffer B { uint c; uint d; } b;
layout(location=0) out vec4 o;
void main(){ uint y=atomicExchange(b.c,5u); uint x=atomicAdd(b.c,1u); o=vec4(x,y,0,0); }
