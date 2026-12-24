<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Model;

class Pedido extends Model
{
    protected $table = 'pedido';

    public $timestamps = false;

    protected $fillable = ['cliente', 'produto_id', 'quantidade', 'total'];
}
