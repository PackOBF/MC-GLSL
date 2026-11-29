#version 150
layout(std140) uniform U { float value; };
void main(){ gl_Position=vec4(value); }
