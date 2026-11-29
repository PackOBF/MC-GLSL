#version 150
// expect-validation: not-an-lvalue
void main(){ vec2 v = vec2(1); v.xx = vec2(0); }
