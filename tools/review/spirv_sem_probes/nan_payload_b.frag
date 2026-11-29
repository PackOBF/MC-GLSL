#version 430
layout(location=0) out vec4 o;
void main(){ o=vec4(uintBitsToFloat(0x7fc00002u)); }
