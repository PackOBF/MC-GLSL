#version 150
// expect-validation: return-type
int f(){ return vec2(0); }
void main(){ f(); }
