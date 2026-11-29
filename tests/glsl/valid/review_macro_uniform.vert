#version 450
#define PARAM uniform float
PARAM engineValue;
void main(){gl_Position=vec4(engineValue);}
