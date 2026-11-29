#version 150
// expect-validation: constructor
uniform sampler2D tex;
void main(){ vec2(tex); }
